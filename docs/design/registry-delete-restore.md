# レジストリの削除と復元

指定したキー・値のトランザクション削除と復元を扱い、Windows管理情報の意味や参照関係は修復しない。AppContainer profile・Appx package等は製品名の文字列一致だけで清掃対象を決めない。

## インターフェース

操作は`Core`へ集約する。CLIは`registry-delete --view <32|64> [--access-mode <normal|backupRestore>] [--value-name <name> | --value-name=] [--recursive] [--dry-run] -- <key>`と`restore`・`registry-restore <operation-id>`、MCPは`delete_registry`・`restore_registry`を提供する。値名省略はキー、空文字は既定値で、値削除の再帰指定は拒否する。相対パス・空segment・wildcard・キーパスsegmentの`/`は拒否する（`/`を含む子キーは親の再帰削除で扱える）。`backupRestore`は明示指定だけで、64bit・view 64に限りACLを書き換えない（[保護アクセス](../agents/registry-deletion.md#保護アクセス)）。

## 削除と保全の順序

schema 5の記録に値型と生バイト列、キーのOwner・Group・DACL・SACLを保持する。保持したHKEYを`NtOpenKeyTransactedEx`でtransactionへ接続して削除をstageし、元データが見える状態でsnapshotを取り、snapshot・manifest・intentをflush・検証してからcommitし、receiptを永続化する。この順序を入れ替えず、KTM非対応時に非トランザクション削除へ落とさない。権限不足やsnapshot失敗ではロールバックする。dry-runは同じ接続とsnapshotの読取りまでを行い、書込みはしない。

保存データは現在のユーザーとSYSTEMだけの非公開ACLで作る。正式intentの公開前に止まった記録は`not_committed`、公開後の失敗は`ambiguous`とし、現在のキーの有無からcommitを推測しない。`operations`は検証できない記録を`unreadable`として示す。詳細は[記録の公開と整理](../agents/registry-snapshot-publication.md)にある。

## 復元

トランザクション内で新規作成だけを許し、既存のキー・値を上書き・マージしない。競合やOwner/SACLの権限不足はロールバックし、snapshotを保全する。commitとreceiptの間の中断は`ambiguous`として保持する。snapshotの消費だけの失敗は`restored`とwarningで返し、`maintain --apply`が回収する。

## 結果不明・検証不能な記録の明示確認

`ambiguous`や所有予約のない`.registry-pending-`本文の記録があると容量を確定できず削除が止まる。本人だけが`prunlet --config <cfg> registry-acknowledge <operation-id> [--dry-run | --apply]`（CLI専用、既定dry-run）で解除できる。記録は動かさず、storeルートの`<id>.registry-acknowledgement.json`に記録の全memberとディレクトリのidentity・security・sha256を束縛する。一致する間は削除を止めず、`restore`・`purge`・整理は拒否する。束縛が崩れれば元の止まりに戻して警告し、再実行で束縛し直すか、記録が確定済みなら確認記録だけを取り除く。旧領域の記録も照合する。実装は`src/rust/registry/acknowledgement.rs`、結果の種類はそのテストを正本とし、容量は[復元データの自動整理](recovery-cleanup.md)を参照する。

## 対象とリンク

対象はローカルHKCU/HKLM/HKUの絶対キーで、ルート・HKCR/HKCC・remote・レジストリリンク・検証できない記録は拒否する。`HKCU\Software\Classes`配下だけは検証済みaliasを同じtransactionへ接続する（[リンクとClasses alias](../agents/registry-link-alias-guard.md)）。

## 通常Windowsのnative session

MSIXの仮想viewでtransactionが使えなくても非transaction操作へ切り替えず、`registryScope=nativeWindows`で通常デスクトップのsessionへ委任する（[native session](../agents/registry-deletion.md#native-session)）。
