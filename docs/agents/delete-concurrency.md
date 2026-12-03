# 並列削除

並列削除はclaim取得順・全preflight完了後の実行・process共通worker上限（4）を維持する（`files::coordination`）。claimは共通lockのslotで、対象と祖先を名前のhashでslotへ割り当て（`files::decide::claim_slots`）、対象は排他・祖先は共有で要求し、同じslotは排他を優先する。ハードリンク検出による排他再実行は廃止した（多重リンクのファイルも通常どおり削除する）。MCP要求枠とfile worker枠を分け、registry privilege変更をfile workerと並行させない。共通ロックの待機・取得は進捗として通知し、`service::Runtime`がstderrへ診断を出す。

使用中の対象は待たずに`failed`として返し、結果に診断を添える。CLIの`delete-queue`系は廃止し、全OSで`delete-queue was removed; locked targets now return failed. Close the application and run delete again.`の明示エラー（終了コード1）を返す。MCPの`delete_files`に`action`・`jobId`はなく、指定は`-32602`で拒否する。待機・取消・結果保持の仕組み（メモリー上のジョブ、worker、macOSのMach IPC）は持たない。

拒否・失敗・不明結果は自動再送しない。使用中の対象は、利用者がアプリを閉じてから通常の`delete`を呼び直す。設計は[削除と復元のデータフロー](../design/file-deletion-dataflow.md)、旧待機キューの廃止は[廃止した待機キュー](../design/delete-wait-queue.md)を参照する。
