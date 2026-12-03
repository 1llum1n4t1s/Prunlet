# 削除と復元のデータフロー

Windowsでは、入力パスを正規化し、対象・祖先・保護領域・リンクを検証する。全対象のpreflightを終えてからWindowsゴミ箱へ移す。末尾名がWindows予約名の実在する通常ファイル（非ディレクトリ・非reparse）だけは、Shell試行をせず固定ハンドルで永久削除する。通常名の対象は、Windowsが大きすぎると明示した場合、またはゴミ箱利用不可と対象ボリュームの即時削除設定を確認できた場合で、生成先や別原因の失敗がなく、保持した元実体と再固定した名前・親・属性が一致したときだけ、同じ要求内で永久削除する。その他の失敗・不明状態からは永久削除へ切り替えない。再帰指定のない非空フォルダーは拒否し、リンク先を走査しない。独自退避・別ボリュームへのコピー・自動昇格は行わない。条件と手順の詳細は[Windows固定削除と失敗診断](../agents/windows-fixed-deletion.md)を参照する。

判断は`files::decide`の純粋関数に集約し、`files::recordless`は観測（`observe`）→判断（`decide`）→実行の順で進める。永久削除の木は、パス1で前順に全entryを相対openで捕捉して保持し、パス2で後順に空確認・即時削除設定の再照合・固定handleの削除を行う2パスで消す。テストの障害注入は呼び出しごとの`Probe`で行う。

新規ファイル削除では、操作ID・PIDL・File ID・内容hash・size・ACL snapshotを復元用に永続化せず、manifest・monitor・index・retirement・復元stageも作成しない。処理中の安全確認に使う情報と永続的な操作記録を区別する。共通の`maintenance.lock`は排他制御用の固定ファイルであり、操作記録ではない。Windowsでは実効ユーザーを所有者に明示して作成し、DACLは親から継承し、開くときに所有者は検査しない。

互換入力の`volumeRecoveryDirectories`は、各エントリの値を保護領域として評価する。値のドライブrootが存在しないと確認できた（Win32 2・3）エントリだけは、今回の対象が存在し得ないため評価から除外し、結果の`warnings`へ出す。ドライブ未準備（21）・不正な形・権限などで確認できない失敗は検証失敗（fail-closed）とし、値が存在するボリューム上でキーが別ボリュームを指す設定も拒否する。`migrate`のstore位置判定は変えない。

Shellがゴミ箱への移動を成功と返した場合は、返却項目だけを一時的に開き、保持した元実体のFile IDと照合する。識別できない場合や不一致は`ambiguous`とし、記録やゴミ箱全体の走査は行わない。この照合は事後の検出であり、Shell直前の名前差し替えで別実体が移ること自体は防げない。

`files::recordless`の同期削除結果は、`dryRun`・`items`・`warnings`を持つ。項目は`path`・`kind`・`status`・任意の`error`で、状態は`recycled`・`permanently_deleted`・`would_recycle`・`would_permanently_delete`・`already_absent`・`failed`・`ambiguous`である。`permanently_deleted`は元名をゴミ箱へ移さず削除したことを示し、別ハードリンクやバックアップの消去は保証しない。dry-runは予約名の通常ファイルをwould_permanently_deleteで示し、それ以外はWindowsの最終判定を予測できないことを警告する。事前検査で失敗した項目の`kind`は、リンク先を辿らず種別を判定できた場合だけ実際の種別にし、できなければ`file`のままにする。`failed`・`ambiguous`はCLIの非ゼロ終了とMCPの`isError`へ反映する。結果不明時は同じ削除を再送せず、元対象とWindowsのゴミ箱を確認する。

復元と保持期間の管理はWindowsのゴミ箱で行う。Windowsが完全削除した実体をPrunletが復元できるとは扱わない。ハードリンクの別名は実体を共有し、外部別名からの書込みがゴミ箱内にも反映される。属性・ADS・ACLはWindowsが移す同じオブジェクトの状態で、保存時点の不変コピーやACL再適用は提供しない。

1回に受け付ける対象数は入口ごとに上限を持ち（Windows同期は1024件、MCPは256件など）、超過は何も変更せず全体を拒否する。値と根拠は[削除要求の件数上限](../agents/delete-input-limits.md)を参照する。

対象のclaim取得順・process共通worker上限・重複/親子の排他・全preflight完了後の実行を維持する（[並列削除](../agents/delete-concurrency.md)）。ハードリンクの保護と、使用中の対象を待つ待機キューは廃止した（[廃止した待機キュー](delete-wait-queue.md)）。MCP要求枠とfile worker枠を分け、registry privilege変更をfile workerと並行させない。共通ロックの待機・取得は`files::coordination`が進捗として通知し、`service::Runtime`がstderrへ診断を出す。`protocol::mcp`は要求に`progressToken`がある場合だけ`notifications/progress`も返し、処理終了時に通知を無効化して最終応答後の通知と別要求への混入を防ぐ。

失敗項目の`error`は`files::recordless`が組み立て、共有・ロック違反とアクセス拒否ではRestart Managerだけで保持元（上限8件）を照会する。診断は失敗後の現在値で、元の結果を維持し、再試行やプロセス停止へ結び付けない。詳細は[Windows固定削除と失敗診断](../agents/windows-fixed-deletion.md)を参照する。
