# レジストリの削除と復元

この機能は指定したキー・値のトランザクション削除と復元を扱い、Windows管理情報の意味や参照関係を修復しない。AppContainer profile・Appx package等の混在データは、専用の検証処理がなく`DeleteAppContainerProfile`も失敗時の状態が不定なため、製品名の文字列一致だけで清掃対象を決めない。

## インターフェース

レジストリ操作も`Core`へ集約する。CLIは`registry-delete --view <32|64> [--access-mode <normal|backupRestore>] [--value-name <literal-name> | --value-name=] [--recursive] [--dry-run] -- <single-key-path>`、MCPは`delete_registry`と`restore_registry`を提供する。CLIの`restore`・`registry-restore`は`<operation-id> [--access-mode ...]`を受け取り、レジストリ専用である。削除要求はview必須、値名省略はキー、空文字は既定値で、値削除の再帰指定は拒否する。キー名内のcolonはリテラルで、ドライブパスやURLとして展開せず、相対パス・空segment・wildcardは拒否する。区切りとの曖昧さを避けるため、直接指定するキーパスのsegmentに`/`を含む対象も拒否する（値名の`/`は受け付ける）。`/`を含む名前の子キーは、親キーの再帰削除で一緒に削除・復元できる。

アクセス方式は要求ごとに`normal`（既定）か明示`backupRestore`で選ぶ。後者は64bit OS・64bitプロセス・view 64に限り、権限不足から自動で切り替えず、ACL・Ownerも書き換えない。詳細は[保護アクセス](../agents/registry-deletion.md#保護アクセス)にある。

## 削除と保全の順序

schema 5の`registry-manifest`・snapshot・intent・receiptで、未知の値型も含め型のuint値と生バイト列、キーごとのOwner・Group・DACL・SACL（Mandatory Labelを含む）を保持する。実削除は非トランザクションの対象または親HKEYを保持し、その同じオブジェクトをRootDirectory・空の相対名で`NtOpenKeyTransactedEx`に渡す。まず削除をトランザクション内へstageし、元データが外部に見える状態で、保持したHKEYからsnapshotを取る。snapshot・manifest・intentをflush・ハッシュ検証してからcommitし、完了receiptを永続化する。したがって削除の確定前に保全データが永続化される。この順序を入れ替えず、KTM非対応時に非トランザクション削除へ落とさない。権限不足やsnapshot失敗ではcommitせずロールバックする。

dry-runは実削除と同じ原本・アクセス権・再帰範囲で各対象のtransaction接続を確認してsnapshotを読むが、stage・書込み・commitはしない。transaction非対応のviewを`would_delete`として通過させないが、その後の外部変更や実削除の成功は保証しない。

保存データはOwnerを現在のユーザーSID、アクセス主体を現在のユーザーSIDとSYSTEMだけとする非公開ACLで最初から作り、公開は`registry::storage`が担う。正式intentの公開前に止まった記録は`not_committed`とし、公開後の失敗は`ambiguous`として保全する。いずれも現在のキーの有無からcommitを推測しない。`operations`は記録単位で読取りを隔離し、検証できない記録は一覧全体を失敗させず、`lifecycleState: "unreadable"`と読めない理由の`error`を付けて示す（復元・削除できる状態とは示さない）。詳細は[記録の公開と整理](../agents/registry-snapshot-publication.md)を参照する。結果不明または検証不能な記録が容量を確定できず削除を止め続ける場合の本人による解除は、[結果不明・検証不能な記録の明示確認](#結果不明検証不能な記録の明示確認)に従う。

## 復元

復元はトランザクション内で新規作成だけを許し、既存キー・値・空の既定値を上書きもマージもしない。値復元は書込みをstageしてから、保持した親HKEYで同名値の不存在を確認する。既存値ならロールバックし、競合する外部書込みがあればcommitが失敗して外部値を保全する。Owner/SACLの適用権限不足もロールバックしsnapshotを保全する。commitとreceipt永続化の間の中断は`ambiguous`としてpayloadを保持し、推測した復元・自動整理を拒否する。complete公開後にsnapshotの消費だけが失敗した場合は`restored`のままwarningで返し、後続の`maintain --apply`が回収する。

## 結果不明・検証不能な記録の明示確認

`ambiguous`の記録、または所有予約のない`.registry-pending-`本文（理由`unreserved_pending`）だけが原因で読めない記録が1件でもあると、容量を確定できずレジストリ削除が無期限に止まる。本人が対象を指定したときだけ、`prunlet --config <cfg> registry-acknowledge <operation-id> [--dry-run | --apply]`でこの止まりを解除できる。`operation-id`は1件だけ必須で、既定はdry-runである。CLI専用であり、MCP・AI向け案内・自動経路（installer・定期保守・hook）には載せない。AIのshellからの`--apply`もhookでは拒否せず、`purge --apply`と同じ扱いとする。

- 確認は記録を消さず、中身も動かさない。storeルートに`<id>.registry-acknowledgement.json`を置き、記録ディレクトリの全member（`operation.lock`と所有予約のないpendingを含む）のidentity・security・長さ・sha256と、ディレクトリ自体のidentity・securityを束縛する。本文は束縛だけで決まる決定的な内容とし、時刻を含めない。dry-run（`would_acknowledge`）と`--apply`は同じ本文を作る。
- 束縛が現在の記録と一致する間は`acknowledged`とする。削除を止めず、容量にはsnapshotとそのpending本文の長さだけを数える。整理しない。`restore`・`purge`・保持期限の整理は拒否する。確認はcommitの結果を決めない。レジストリの現状は読まず、commitを推測しない。
- `registry-reconcile`は理由別に次のとおりで、解除の前後で変わらない。旧領域（`backupDirectory/<id>`）の記録では、`migrate`の前は`ambiguous`も含めて項目を返さずコマンドエラー（終了コード1）になる（解除の前後とも同じ）。以下は通常の場所の記録の場合である。`ambiguous`の記録は`ambiguous`を項目で返す。所有予約のないpendingの記録（`ambiguous`との併存を含む）は、項目を返さずコマンドエラー（終了コード1）になる。manifestがあれば所有予約を開けずに失敗し、なければ`Registry pending body has no reservation; retained.`で失敗する。どのキーの記録かを確かめる手段は、`registry-acknowledge`のdry-runの`items`（`kind`・`path`）である。
- 束縛が崩れた（memberの追加・変更・差替え、確認記録の破損、記録ディレクトリの消失）場合は元の止まりに戻し、記録と確認記録を変更せず保全して「acknowledgement differs; retained」を警告に出す。`operations`は照合できない確認済みを`unreadable`として示す。
- 崩れた後の戻し方は、`registry-acknowledge`の再実行である。判定から書込みまでを共通ロックの排他下で行い、確認記録が読めない・壊れている場合も次の2通りのどちらかで処理する。束縛し直しは「明示の解除をもう一度行う」ことであり、確認記録を同じ規則で作り直すだけで記録は書き換えない。
  - 記録が今も止まっている（`ambiguous`・予約のないpending）とき: dry-runは`would_reacknowledge`と崩れた理由（`acknowledgement.previousMismatch`）を示し、`--apply`は確認記録を現在の中身へ束縛し直して`reacknowledged`を返す。
  - 記録がもう止まっていない（completeなど確定した状態）とき: dry-runは`would_retire_acknowledgement`、`--apply`は確認記録だけをstoreの固定handle削除（`storage::remove`）で取り除いて`acknowledgement_retired`を返す。以後は`restore`・`purge`が通常どおり使える。
- 旧領域（`backupDirectory/<id>`）の`ambiguous`も確認できる。確認記録はstoreルートに置くため、`scan`が確認記録の名前の分岐で通常の場所と同じ束縛の照合（`matching`）を行う。一致すれば容量に数え、`operations`にも`acknowledged`として出す。崩れていれば照合できない確認済みとして元の止まりへ戻し、警告を出す。`migrate --apply --if-needed`が旧領域を走査しない準備済みの経路でも、削除前の`scan`で必ず照合される。確認後の`migrate --apply`は、その記録を移動せずに準備済み（`registryReady`）として扱い、記録は元の場所に残る。旧領域の記録は所有予約のないpendingを含めず、manifestのない記録も確認できない。
- 拒否する場合（`failed`）: 止まっていない記録（purgeを案内）、`terminal`・移行の制御記録がある記録、新旧の置き場所の両方にある記録、確認記録がなく新旧どちらにも見つからない記録、`ambiguous`・`unreserved_pending`以外の理由で読めない記録（確認記録があっても取り除かない）、確認記録と同時に`.pending`の確認記録がある場合。既存の確認記録が一致するときは書き換えず`already_acknowledged`を返す。
- 状態と結果（`--apply`の結果。dry-runは`would_`を付けた同名で、書かない）:

| 記録 | 確認記録 | 結果 |
|---|---|---|
| 止まっている | なし | `acknowledged` |
| 止まっている | 一致 | `already_acknowledged` |
| 止まっている | 崩れた・読めない | `reacknowledged` |
| 止まっていない | あり | `acknowledgement_retired` |
| 新旧どちらにもない（記録ディレクトリが外から消えた） | あり | `acknowledgement_retired`（確認記録だけを取り除く。それまで`scan`は旧領域・通常の場所とも照合できない確認済みとして警告し、削除を止める） |
| 新旧どちらにもない | なし | `failed`（見つからない） |
| 旧領域の親（`backupDirectory`）が見えない・フォルダーでない・reparse point | あり・なし | `failed`（旧領域を判定できない。確認記録は取り除かない） |

- 対象外: 予約ファイルが壊れている・空の記録、改変の疑いのある記録、確認済みの容量だけで予算を超える場合。いずれも保全して止まりを維持する。

実装は`src/rust/registry/acknowledgement.rs`、公開と整理の規則は[記録の公開と整理](../agents/registry-snapshot-publication.md#未commitの分類と整理)、容量への数え方は[復元データの自動整理](recovery-cleanup.md)を参照する。

## 対象とリンク

対象はローカルHKCU/HKLM/HKUの絶対キーで、PowerShell形式も受け付ける。ルート自体、mergedなHKCR/HKCC、remote、relative、レジストリリンク、未知のschema・metadataや検証できない復元記録は拒否する。例外は実効ユーザーの`HKCU\Software\Classes`が祖先にある要求だけで、検証済みの既知aliasを読み取り専用で解決し、実削除と復元ではaliasも同じtransactionへ接続してwrite guardを得る。通常keyは`OBJ_DONT_REPARSE`で開き、REG_LINK値の欠落だけを証明にしない。詳細は[リンクとClasses alias](../agents/registry-link-alias-guard.md)にある。保持条件と整理は[復元データの自動整理](recovery-cleanup.md#復元データの自動整理)を参照する。

## 通常Windowsのnative session

MSIX由来の仮想viewでtransactionが使えなくても非transaction操作へ切り替えず、`registryScope=nativeWindows`を明示して通常デスクトップの期限付きsessionの同じCoreへ委任する。手順は[native session](../agents/registry-deletion.md#native-session)と[連携手順](../integration.md#通常windowsのレジストリを明示して操作する)を参照する。
