# 復元データの自動整理

保持制御はレジストリschema 5専用で、既定7日・合計1 GiBである。事前容量走査・整理前後の再走査・共通ロック・単一超過時だけの予算を維持する。Windowsゴミ箱のファイル実体と移行待ちの旧ファイルは容量・期限・purgeの対象に含めない。

レジストリ削除前・明示`maintain`・非表示の定期保守でレジストリ復元データを整理する。ファイル削除はレジストリの容量保守や旧root走査を起動しない。`operations`とMCPの`list_operations`はレジストリ一覧、`purge`と`maintain`もレジストリ専用である（`maintain`は末尾で[自アプリの一時物の整理](housekeeping.md#更新導入後の一時物の自動整理)も行うが、ファイルの復元データや容量には関与しない）。手動整理はCLIの明示適用だけとし、MCPへpurgeを追加しない。

検証できないACL・snapshot・未確定commitは保全し、自動整理で捨てない。本人が`registry-acknowledge`で確認した記録（[契約](registry-delete-restore.md#結果不明検証不能な記録の明示確認)）は、束縛が一致する間だけsnapshotとそのpending本文の長さを容量に数え、整理しない。旧領域（`backupDirectory/<id>`）の確認済み記録も、`scan`が確認記録の名前から同じ束縛を照合し、一致すれば容量に数えて`operations`に`acknowledged`として出し、崩れていれば止まりへ戻す。崩れた確認記録は、再実行で束縛し直すか、記録が確定していれば取り除く（[契約](registry-delete-restore.md#結果不明検証不能な記録の明示確認)）。`maintain --audit-records`の完全監査と通常容量走査を区別する。旧ファイルの型別index・終了履歴・外部不在判定を、新しいファイル通常経路の管理機構として復活させない。

レジストリの復元・purge完了後は、snapshotが消費済みで正式完了receiptがある記録から、残存memberのidentity・security bytes・長さ・hashを束縛する`<id>.terminal.json`を作る。完了時点から保持期間を過ぎた記録だけを整理し、先にterminalのhashに結び付けた`<id>.terminal-cleanup.json`を永続化する。途中でmanifestが消えても保存済みinventoryで残存memberを検証して再開し、未知memberや差替えは保全する。これらはレジストリ専用であり、ファイルの終了履歴を作る機構ではない。

移行・terminal・terminal-cleanup・確認（`<id>.registry-acknowledgement.json`）の制御記録の公開は`registry::storage`が扱う。中断したpendingの再公開には、呼出元が同じ記録の証拠から本文を再構成し、既存prefixとの一致を検証する必要がある。pending本文だけを権威にせず、正式名との共存や不一致は保全する。この再構成方式はsnapshot・receiptの公開には一般化しない。

## 容量上限の一度だけの移行

latest導入時に`capacityDefaultMigrationVersion`が欠落または1未満の既存設定だけを対象に、`maxRecoveryBytes`を1 GiB、移行印を1へ一度だけ更新する。移行済み印と移行後の利用者変更を尊重し、未知の設定・ACLを保持する。設定読込やdry-runへ設定書込みを持ち込まない。詳細の動作検証は[導入検証](../verification.md#latestインストーラー)を参照する。
