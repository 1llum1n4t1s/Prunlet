## フックのshell解析境界

`protocol::hook`は`Bash`・`exec_command`・`functions.exec_command`・`PowerShell`の入力を検査し、検査できなければ拒否へ倒す。

- T1: 4ツール以外は`{}`。T2: 入力がオブジェクトでない・`command`/`cmd`がない・文字列でなければ拒否。T3: 両方あれば両方を検査。
- T4〜T8: 系統は入口で1つだけ決め、重ねて読まない。`Bash`はPOSIX、`PowerShell`（T8）はPowerShell。`exec_command`は`shell`で決める。

  | shell | 系統 |
  |---|---|
  | `pwsh`・`powershell` | PowerShell |
  | `cmd` | CMD |
  | `bash`・`sh`・`zsh` | POSIX |
  | 未指定 | WindowsはPowerShell、他はPOSIX |
  | 未知 | WindowsはCMD、他はPOSIX |

  - 照合はCodexの`detect_shell_type`と同じく、大文字小文字を区別して完全一致、次に`file_stem`で照合する。
  - Windowsの`bash`・`sh`・`zsh`は`find_shell`（`which` 8.0.0の規則、PATHの空項目と`~`は写さない）とCodexの退避先で探し、無ければCMDで読む。テストでは見つかったものとして扱い、`Verify-HookParsing.ps1`は両方を実プロセスで確かめる。
- 構文エラーはどの系統でも拒否（`P1`・`S1`）。Windowsでshell未指定はPowerShellだけで読むため、bashの`>&-rm`は見逃し、bash構文は誤拒否になる（[検出保証の範囲外](../integration.md#検出保証の範囲外)）。

| 系統 | 解析 | 詳細 |
|---|---|---|
| POSIX | `brush-parser`のAST（`posix/`） | [POSIX解析と判定表](../agents/hook-posix-parsing.md) |
| PowerShell | 常駐pwshの公式Parser（`powershell/`） | [PowerShell解析](../agents/hook-powershell-analyzer.md) |
| CMD | 許可制の文字列検査（`cmd.rs`） | [CMD規則](../agents/hook-cmd-rules.md) |

3系統は`command.rs`の判定表（削除語の表は1つ）を共有する。`wrap.rs`はラッパーの本文を対応する系統へ再帰させ、`ssh.rs`は`ssh`先を削除語の字句検査だけで拒否し、`model.rs`は拒否理由を持つ。

- 拒否文は`Prunlet rejected this command: <category> (<規則ID>); detected token "<語>"; interpretation=<系統>.`で、形式は[連携手順](../integration.md#hookの検査範囲)。
- 失敗（panic・期限切れ・入れ子超過・pwshなし）は拒否側。stdoutは常にJSON1行・終了コード0。期限（9秒）はフックの入口から数え、計時は[フックの計時の記録](../agents/hook-timing-log.md)へ追記する。
- 定型構文は一律には拒否せず、実行されうる語だけを判定し、静的に決まらない実行名・本文・標準入力は拒否する。
- 本人が決めた規則: G1、cmd本文の動的値の拒否、W4・P6・S9、パスのない`prunlet`を信頼しないこと、SSHの素通しなし。

拒否・許可の正本は`rules.json`で、検証は[フックの規則表と検証](../agents/hook-rules-table.md)。
