# レジストリの削除

レジストリは[専用設計](../../DESIGN.md#レジストリの削除と復元)のstage・snapshot・永続化・commit順、完全security bytes照合、schema 5の作成時からの非公開ACL、曖昧状態の保全を維持する。非トランザクション削除へのfallbackを追加しない。`restore`（`registry-restore`の別名）・`operations`・`purge`・`maintain`はレジストリ専用（`maintain`の末尾の自アプリ一時物の整理を除く）で、MCPは5ツールを維持する。結果不明・検証不能な記録を本人が解除する`registry-acknowledge`はCLI専用とし、MCPのツール・AI向け案内・hookの案内・installer・定期保守などの自動経路から呼ばず、勧めない（契約は[設計](../design/registry-delete-restore.md#結果不明検証不能な記録の明示確認)）。レジストリ記録は`backupDirectory/.registry-records-v1/{id}`へ置き、manifestの`MetadataRoot`は共通基点を保持する。保存・公開・未commit分類は[registry-snapshot-publication.md](registry-snapshot-publication.md)、リンクとClasses aliasは[registry-link-alias-guard.md](registry-link-alias-guard.md)を読む。

## 保護アクセス

- 削除・dry-run・復元ごとに`--access-mode backupRestore`（MCPは`accessMode`）を明示する。既定は`normal`で、権限不足から自動選択せず、記録から自動的に強い権限を有効化しない。ACL・Ownerは書き換えない。
- 64bit OS・64bitプロセス・view 64に限る。バックアップ／復元オプションはWOW64 view指定を無視するため、view 32は原本・privilege・transactionを開く前に拒否し、復元時の記録がview 32でも停止する。
- 実効呼出し元の`SeBackupPrivilege`・`SeRestorePrivilege`を一時有効にし、既存キーのnative openに`REG_OPTION_BACKUP_RESTORE`を加える。ローカルは実効tokenの複製を専用スレッドへ設定し、native sessionは認証した呼出し元の要求別tokenを使う。process tokenを強めたまま持ち越さない。
- 通常・rawリンク検査・transaction接続・再帰子・復元で同じ方式を使い、`OBJ_DONT_REPARSE`とリンク検査を維持する。privilege復元の失敗とcommit結果は別に報告する。方式は退避データのidentityではないためschema 5は変えない。dry-runも実削除に必要な実効権限・transaction接続を確認する。
- 実効ユーザーのClasses別名の例外は、検証・競合検出に限り、任意リンクの追跡へ広げない。Windows管理情報の参照整合の修復に汎用削除を流用しない。

## native session

- scopeの明示選択（`registryScope=nativeWindows`と専用接続情報）が必要である。MSIX由来の仮想viewでtransactionが使えなくても非transaction操作へ切り替えず、通常デスクトップの期限付きsessionの同じCoreへ委任する。汎用コマンドbroker・サービス・タスク登録・仮想viewからのfallbackは追加しない。
- 検証起動は`Verify-RegistrySession.ps1`のPrepareで固定した入力に対する`Start -AssertNativeWindows`で行い、通常起動と`runas`で起動できる。UAC同意は代行せず、入力のread handle・hash、nonce、原子的な開始claim、親の生存・期限、通常/管理者の実token、readyとRun permitを照合し、遅延起動や曖昧な開始を拒否する。
- sessionはlocal・同じログオン・同じexeに限り、期限後は新規受付を停止するが進行中のCoreを強制終了しない。session固有の権限を呼出元へ貸さない。
- scope識別はmanifestとsnapshotのhash内に保存し、machine・SID・viewの一致を復元前に確認する。scope欠落の旧記録をnativeと推定せず、異なるscopeからの復元を拒否する。restoreのIPC分岐は共通ロックの取得前に行い、server側だけが共通ロックを取る。
- deleteのoperationIdはclientで先に決め、切断・応答喪失後は同じ削除を再送せず`registry-reconcile <operation-id>`で照合する。接続・scope・認証の不一致は元対象と復元データを保持して停止する。

## 保持制御

保持制御はレジストリschema 5専用で、既定7日・合計1 GiB、事前容量走査・整理前後再走査・共通ロック・単一超過時だけの予算を維持する。Windowsゴミ箱のファイルと未移行旧ファイルは容量・期限・purgeに含めず、ファイル削除・通常一覧・通常保守は旧ファイル操作ディレクトリを走査しない。手動整理はCLI明示適用のみで、MCPへpurgeを追加しない。更新・導入が残した自アプリの一時物は`src/rust/housekeeping.rs`が`maintain`時にだけ整理し、名前・所有印の完全一致とCore削除への委譲を保つ（[設計](../../DESIGN.md#更新導入後の一時物の自動整理)）。
