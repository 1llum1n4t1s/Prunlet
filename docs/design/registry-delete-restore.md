# レジストリの削除と復元

この機能は指定したキー・値のトランザクション削除と復元を扱い、Windows管理情報の意味や参照関係を修復しない。AppContainer profile・Appx package等の混在データは、専用の検証処理がなく`DeleteAppContainerProfile`も失敗時の状態が不定なため、製品名の文字列一致だけで清掃対象を決めない。

## インターフェース

レジストリ操作も`Core`へ集約する。CLIは`registry-delete --view <32|64> [--access-mode <normal|backupRestore>] [--value-name <literal-name> | --value-name=] [--recursive] [--dry-run] -- <single-key-path>`、MCPは`delete_registry`と`restore_registry`を提供する。CLIの`restore`・`registry-restore`は`<operation-id> [--access-mode ...]`を受け取り、レジストリ専用である。削除要求はview必須、値名省略はキー、空文字は既定値で、値削除の再帰指定は拒否する。キー名内のcolonはリテラルで、ドライブパスやURLとして展開せず、相対パス・空segment・wildcardは拒否する。

アクセス方式は要求ごとに`normal`（既定）か明示`backupRestore`で選ぶ。後者は64bit OS・64bitプロセス・view 64に限り、権限不足から自動で切り替えず、ACL・Ownerも書き換えない。詳細は[保護アクセス](../agents/registry-deletion.md#保護アクセス)にある。

## 削除と保全の順序

schema 5の`registry-manifest`・snapshot・intent・receiptで、未知の値型も含め型のuint値と生バイト列、キーごとのOwner・Group・DACL・SACL（Mandatory Labelを含む）を保持する。実削除は非トランザクションの対象または親HKEYを保持し、その同じオブジェクトをRootDirectory・空の相対名で`NtOpenKeyTransactedEx`に渡す。まず削除をトランザクション内へstageし、元データが外部に見える状態で、保持したHKEYからsnapshotを取る。snapshot・manifest・intentをflush・ハッシュ検証してからcommitし、完了receiptを永続化する。したがって削除の確定前に保全データが永続化される。この順序を入れ替えず、KTM非対応時に非トランザクション削除へ落とさない。権限不足やsnapshot失敗ではcommitせずロールバックする。

dry-runは実削除と同じ原本・アクセス権・再帰範囲で各対象のtransaction接続を確認してsnapshotを読むが、stage・書込み・commitはしない。transaction非対応のviewを`would_delete`として通過させないが、その後の外部変更や実削除の成功は保証しない。

保存データはOwnerを現在のユーザーSID、アクセス主体を現在のユーザーSIDとSYSTEMだけとする非公開ACLで最初から作り、公開は`registry::storage`が担う。正式intentの公開前に止まった記録は`not_committed`とし、公開後の失敗は`ambiguous`として保全する。いずれも現在のキーの有無からcommitを推測しない。詳細は[記録の公開と整理](../agents/registry-snapshot-publication.md)を参照する。

## 復元

復元はトランザクション内で新規作成だけを許し、既存キー・値・空の既定値を上書きもマージもしない。値復元は書込みをstageしてから、保持した親HKEYで同名値の不存在を確認する。既存値ならロールバックし、競合する外部書込みがあればcommitが失敗して外部値を保全する。Owner/SACLの適用権限不足もロールバックしsnapshotを保全する。commitとreceipt永続化の間の中断は`ambiguous`としてpayloadを保持し、推測した復元・自動整理を拒否する。complete公開後にsnapshotの消費だけが失敗した場合は`restored`のままwarningで返し、後続の`maintain --apply`が回収する。

## 対象とリンク

対象はローカルHKCU/HKLM/HKUの絶対キーで、PowerShell形式も受け付ける。ルート自体、mergedなHKCR/HKCC、remote、relative、レジストリリンク、未知のschema・metadataや検証できない復元記録は拒否する。例外は実効ユーザーの`HKCU\Software\Classes`が祖先にある要求だけで、検証済みの既知aliasを読み取り専用で解決し、実削除と復元ではaliasも同じtransactionへ接続してwrite guardを得る。通常keyは`OBJ_DONT_REPARSE`で開き、REG_LINK値の欠落だけを証明にしない。詳細は[リンクとClasses alias](../agents/registry-link-alias-guard.md)にある。保持条件と整理は[復元データの自動整理](recovery-cleanup.md#復元データの自動整理)を参照する。

## 通常Windowsのnative session

MSIX由来の仮想viewでtransactionが使えなくても非transaction操作へ切り替えず、`registryScope=nativeWindows`を明示して通常デスクトップの期限付きsessionの同じCoreへ委任する。手順は[native session](../agents/registry-deletion.md#native-session)と[連携手順](../integration.md#通常windowsのレジストリを明示して操作する)を参照する。
