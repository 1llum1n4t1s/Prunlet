## 廃止した待機キュー

1.0.60で、使用中の対象を待つ明示的な削除待機キュー（CLIの`delete-queue`・`delete-queue-status`・`delete-queue-cancel`、MCPの`delete_files`の`action`・`jobId`、macOSのMach IPCキュー）を廃止した。

- CLIの`delete-queue`系は全OSで明示エラー（終了コード1）を返し、MCPの`action`・`jobId`は`-32602`で拒否する。`tools.json`と案内文からも外した。
- 使用中の対象は待たず、通常の削除が`failed`を返す。診断はRestart Managerによる保持元の観測だけで、利用者がアプリを閉じてから`delete`を呼び直す（[Windows固定削除と失敗診断](../agents/windows-fixed-deletion.md#失敗診断)）。
- 独自の待機ジョブ・メモリー上の結果・worker・Mach IPCは作らない。待つ必要がある場合も、Prunletがバックグラウンドで再開する経路は持たない。
- 並列削除の維持事項は[並列削除](../agents/delete-concurrency.md)を参照する。
