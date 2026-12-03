# フックの計時の記録

Claude Code のPreToolUseフックはhookに設定したtimeoutを超えると時間切れになり、検査なしで実行される。Prunletの検査は通常12〜100msなので、遅れが起動前・負荷・Prunletの内側のどれかを切り分けるため、`prunlet hook`の1回ごとに計時を追記する。実装は`src/rust/protocol/hook/timing.rs`（入口は`hook/mod.rs`の`run`）、常駐pwshの統計は`powershell/client.rs`の`Client::stats`。既定で有効で、切るスイッチはない。

## 場所と上限

- 保存先は、`--config`のconfig.jsonと同じフォルダーの`.prunlet-hook-timing.<UTC曜日0-6>.jsonl`（日曜が0）。config.jsonは読まない。フォルダーが無ければ作らず、記録しない。
- 1ファイルは1日分。大きさが4 MiBに達したらその日は追記しない。ファイルの更新日時がUTCの当日（begin時の日。保存先の曜日と同じ日で、end行もbeginの日で判定するため、日付をまたいでも前日のファイルを切り詰めない）でなければ、先に切り詰めてから書く（削除はしない）。曜日7枚で合計最大28 MiB。日替わり直後に並行して動くプロセスが切り詰めと追記を競うと、その日の最初の数行を失うことがある。
- 通常のファイル以外には書かない。reparse point・シンボリックリンク・ハードリンク数2以上は、書かず黙って諦める（Windowsは`FILE_FLAG_OPEN_REPARSE_POINT`で開いて属性を照合、Unixは`O_NOFOLLOW`とリンク数）。
- 1行は1 KiB未満で、追記モードの1回の`write_all`で書く。書込みの失敗はすべて無視し、stdout・終了コード・判定へ影響させない。

## 形式（schema 1）

1行1JSON。1回の起動で`begin`と`end`の2行が出る。

- `begin`: `v`・`ev:"begin"`・`pid`・`ver`（Prunletの版）・`t`（UNIXミリ秒）・`created`（プロセスの作成時刻のUNIXミリ秒。WindowsだけGetProcessTimes、他は`null`）。
- `end`: `v`・`ev:"end"`・`pid`・`t`・`tool`（`Bash`・`PowerShell`・`exec_command`・`functions.exec_command`・`other`）・`mode`（`posix`・`cmd`・`powershell`・`none`）・`bytes`（stdinの大きさ）・`ms`・`ps`・`verdict`（`allow`・`deny`）・`rule`（拒否した規則ID、許可は`null`）・`deadline`（入口の期限切れで拒否したか）・`tool_use_id`・`session_id`。
- `ms`: `startup`（入口からstdinの読取を始めるまで。begin行の記録を含む）、`stdin`（読取）、`inspect`（HKLMの許可リストの読取と判定）、`total`（入口からstdoutを書き終えるまで）。
- `ps`: `calls`（常駐pwshへの要求の回数）、`spawned`（pwshを起動した回数）、`busy`（パイプ混雑の再試行）、`ms`（要求の合計時間）、`outcome`（最後の要求の結末。`none`・`reply`・`failed`・`spawn_failed`・`connect_timeout`・`total_timeout`）。
- `tool_use_id`・`session_id`は英数字・`_`・`-`（UUIDを通す）だけの64文字まで、それ以外は`null`。

## 記録しないもの

コマンド本文、拒否の語（token）、作業フォルダー、transcriptのパス、config・CLIのパス、環境変数は記録しない。

## 時間切れの切り分け

Claude Codeのtranscriptの`hook_cancelled`（`durationMs`・`timeoutMs`）の時刻と、`tool_use_id`・`session_id`で突き合わせる。

- 該当する`begin`が無い: Prunletの`main`に入る前（プロセスの起動・ウイルス対策・負荷）で止まった。`begin`の`t`と`created`の差は、起動から入口までの時間。
- `begin`だけで`end`が無い: Prunletの内側の途中で止まった（stdin待ち・判定・pwsh待ち・出力）。`pid`で`begin`と`end`を対にする。
- `end`がある: `ms`で内訳を読む。`total`が小さいのに時間切れなら、出力の受け取り側（呼び出し元）の遅れ。`deadline:true`は入口から9秒（`DEADLINE`）で拒否した印で、`ps.outcome`と`ps.spawned`でpwshの起動待ちかを見る。

判定の期限（`DEADLINE`の9秒）は入口（`run`）から数え、HKLMの許可リストとstdinの読取も含める。値（`DEADLINE`9秒・pwsh解析の`TOTAL`8秒・`CONNECT`6秒）は[PowerShell解析](hook-powershell-analyzer.md)と同じ。
