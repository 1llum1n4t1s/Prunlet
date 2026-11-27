## 明示的な削除待機キュー

Windowsでは通常の同期削除とは別に、CLIの`delete-queue`・`delete-queue-status`・`delete-queue-cancel`で明示的な待機ジョブを扱う。MCPは既存の`delete_files`の`action`に`enqueue`・`status`・`cancel`を追加し、5ツールを維持する。拒否や不明な削除結果からの自動再送には使わない。

同じexeのジョブ専用一時workerとユーザー限定IPCを使い、ジョブ・実体照合情報・結果をメモリーだけに保持する。SID・Windows sessionごとのnamed Mutexで完了保持中を含め最大8 workerに制限する。1要求1〜256パス（同期削除の上限とは独立で、引き上げない。理由は[削除と復元のデータフロー](file-deletion-dataflow.md#削除と復元のデータフロー)）・親を含む照合情報4096項目・IPC入力1 MiBを上限とする。対象・親・再帰対象の子を削除前に固定して事前probeのWin32 32/33だけを1秒間隔で期限なく待ち、実体や再帰範囲の変更を検出したら中止する。全対象が削除可能になってから既存Coreの削除経路を一度だけ呼び、削除開始後は再送しない。取消は開始判定と同じlockで`pending`の間だけ受理する。

状態は`pending`・`running`・`completed`・`failed`・`ambiguous`・`cancelled`・`unavailable`。最終結果は1時間保持し、`expiresUtc`で期限を返す。照会不能・worker終了・期限切れは`unavailable`として結果不明を示す。受付済みなら呼出元のstdio切断後も継続し、workerが初期ACKを返せなければ削除を開始しない。登録MCPでは通常の子をlauncher終了時に停止し、明示キューworkerは受付前にlauncherのWindows jobからの離脱を照合する。Microsoft Store版（MSIX）のPowerShellが起動した子は親のjobを継承しないため、MCPは起動直後に名前で渡されたlauncherのjobがKILL_ON_JOB_CLOSEを持つことを確かめて自分を入れ、開いたhandleはすぐ閉じる（持ち続けるとlauncher終了でjobが閉じない）。入れない場合も起動は続け、キューの受付だけを所属確認で拒否する。 起動時更新の直後に旧launcherの終了時強制終了jobから新しいexeを起動した場合、キューを受け付ける前に再接続を案内する。

待機ジョブIDは復元用操作IDではなく、manifest・snapshot・恒久キュー・操作履歴を作らない。OSやworkerの消失時は結果不明として扱い、再起動後に同じ削除を再開しない。既存の同期削除・保護領域・ゴミ箱移動と永久削除の条件は維持する。
