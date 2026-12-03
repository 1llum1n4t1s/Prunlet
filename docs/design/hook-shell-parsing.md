## フックのshell解析境界

`protocol::hook`は`Bash`・`exec_command`・`functions.exec_command`・`PowerShell`の入力を検査する。入口の規則はT1〜T8とし、判定は「検査できなければ拒否」へ倒す。

- T1: 上の4ツール以外は検査せず`{}`を返す。T2: 入力がオブジェクトでない・`command`と`cmd`のどちらもない・文字列でない場合は拒否する。T3: `command`と`cmd`が併存したら、ホストがどちらを実行するか決められないため両方を検査する。
- T4〜T8: 本文を読む系統を入口で1つだけ決める。`Bash`ツールと`PowerShell`ツール（T8）は、それぞれPOSIXとPowerShellに固定する。`exec_command`系は`shell`の名前で決め、対応は次の表のとおり。複数の系統で重ねて読むことはなく、拒否の基準を系統ごとに緩める読みもない。

  | shellの値 | 系統 |
  |---|---|
  | `pwsh`・`powershell` | PowerShell |
  | `cmd` | CMD |
  | `bash`・`sh`・`zsh` | POSIX |
  | 未指定 | OSの既定（WindowsはPowerShell、それ以外はPOSIX） |
  | 未知の名前 | WindowsはCMD、それ以外はPOSIX |

  - 名前の照合は、Codexの`detect_shell_type`（`shell_detect.rs`）と同じ。大文字と小文字を区別し、空白やピリオドの正規化もせず、まず完全一致で照合し、一致しなければ`file_stem`（場所と拡張子）を外した名前で再び照合する（`/usr/bin/bash`・`pwsh.exe`・`C:\Windows\System32\cmd.exe`）。`PWSH`・`Bash`などの綴りは未知の名前になる。
  - Windowsで`bash`・`sh`・`zsh`を指す`shell`は、Codexが`which`で探すのと同じく、フックのプロセスのPATH（PATHEXTつき）から実行ファイルを探し、見つからなければCodexの退避先（`/bin/bash`・`/usr/bin/bash`・`/bin/sh`・`/bin/zsh`）を確かめる。どちらにも無ければCodexがcmd.exeで実行するため、CMDで読む。モデルが渡したパスは系統の判定にだけ使い、存在は確かめない（Codexと同じ）。探索は`mod.rs`の`find_shell`で、規則は`which` 8.0.0の Windows と同じにする（PATHEXTは`.`で始まる項目だけを使い、未設定なら補わない。候補は名前そのものと、名前がPATHEXTの拡張子で終わらないときのPATHEXT付きの名前。拡張子のある候補は存在だけで、拡張子のない候補は`GetBinaryTypeW`が通るときだけ実行ファイルとみなす）。`which` 8.0.0との既知の差として、PATHの空の項目（作業フォルダーで探す）と先頭の`~`の展開は写さない（フックの作業フォルダーがCodexのものと同じとは限らないため）。存在の判定と`GetBinaryTypeW`の判定は関数として差し込める。Windows以外は探さずPOSIXのまま。表のテスト（`rules.json`の`shell=bash`の行）は環境で変わらないよう、テスト時は見つかったものとして扱う。実プロセスで確かめる`Verify-HookParsing.ps1`は、空のダミーの`bash.exe`・`sh.exe`・`zsh.exe`を置いたフォルダーを自分でフックのPATHの先頭へ足し、見つからない側はPATHを空にした2ケースで確かめる（[hook-rules-table.md](../agents/hook-rules-table.md)）。
  - `Bash`ツールの系統は、ホストを判別せずPOSIXのままにする。ホストを区別する`turn_id`による判別は、実入力で確かめられないため行わない。
- 構文エラーは、どの系統でも拒否する（POSIXは`P1`、PowerShellは`S1`）。
- shell未指定の扱い（本人の決定）: Windowsで`shell`を指定しない`exec_command`は、PowerShellの1系統だけで読む。既知の限界は次の2つ（[検出保証の範囲外](../integration.md#検出保証の範囲外)にも載せる）。
  - ① bashの書き方（`>&-rm -f x`・`<&-unlink x`）は、PowerShellではコマンド名`-rm`・`-unlink`と読まれて許可される。Codexが実際にはcmdで実行した場合だけ、削除が走る。
  - ② bashの書き方の命令は、PowerShellの構文エラーとして`S1`で拒否される（誤拒否側の限界）。

実装は`src/rust/protocol/hook/`にある。

| 系統 | 解析 | 詳細 |
|---|---|---|
| POSIX | `brush-parser`（`=0.5.0`固定）の型付きASTを巡回（`posix/`） | [POSIX解析と判定表](../agents/hook-posix-parsing.md) |
| PowerShell | 常駐pwshの公式Parser（`powershell/`）が返す事象を判定 | [PowerShell解析](../agents/hook-powershell-analyzer.md) |
| CMD | 許可制の文字列検査（`cmd.rs`、C1〜C7）。cmd.exeが実際に走る経路だけ | [CMD規則](../agents/hook-cmd-rules.md) |

3系統は同じ判定表（`command.rs`、削除語の表は1つ）を共有する。自前で持つのは、入口の表、外部の解析器が返したコマンド名と引数を表引きする部分（`command.rs`の`kind_of`・`decide`・`run_kind`と、削除・検索・出力・前置コマンド・シェルの名前の表）、CMDと`ssh`の字句検査だけである。`wrap.rs`は`sh -c`・`pwsh -EncodedCommand`・`Start-Process`などのラッパーの本文を、対応する系統へ再帰して渡す。名前でシェルと分かる位置（`bash`・`pwsh`・`cmd`など）は、コマンドの引数のどの位置にあっても、そのシェルの系統で主として検査する。`posix/nested.rs`は、表に載せた本文実行コマンド（`su`・`runuser`・`sg`・`script`・`flock`）を位置を見ない保守的な検査で、表に無い未知のコマンドの`-c`をただのオプションとして扱う（[詳細](../agents/hook-posix-parsing.md#本文を実行するコマンドの表と-c)）。`ssh.rs`は`ssh`先の文字列を、系統を決められないため削除語の字句検査だけで拒否する。`model.rs`は拒否理由（区分・規則ID・検知した語・解釈系統）を持つ。

- 拒否文は`Prunlet rejected this command: <category> (<規則ID>); detected token "<語>"; interpretation=<POSIX|PowerShell|CMD>.`の形で、削除と判定した拒否にはCLIの使い方を添え、検査の限界による拒否には原因と書き換えの方向だけを短く返す。解釈系統は、拒否した規則を持つ系統を示す。応答形式は[連携手順](../integration.md#hookの検査範囲)を参照する。
- 失敗は拒否側に倒す。判定は64 MiBスタックの別スレッド・`catch_unwind`・6秒の期限で行い、panic・期限切れ・入れ子の超過（括弧64段・ラッパー4段）は拒否する。stdoutは常にJSON1行・終了コード0。pwshがないときは、PowerShellの解析が要る入力だけを拒否する。
- 削除と無関係な定型構文は検査不能として一律には拒否せず、ASTで実行されうる語だけを判定する。静的に決まらない実行名・本文・標準入力は拒否する。動的な値は定数伝播で追い、決められなければ拒否する。
- prunletの信頼は、フックの`--cli-executable`と正規化後に一致するパスだけとし、パスのない`prunlet`は信頼しない（未知のコマンドとして扱われ、削除コマンド名の引数はG1で拒否される）。管理者起動の固定形（`Start-Process cmd -Verb RunAs`）は維持し、固定形以外の昇格`Start-Process`は拒否する。固定形は[連携手順](../integration.md#sandboxとゴミ箱へのアクセス)に集約する。
- 本人が決めた規則: G1（未知のコマンドの引数の語が削除コマンド名と完全一致なら拒否。検索系の位置引数のパターンは除く。`alias:`・`function:`のパスを読み取り系以外のコマンドが取る形と、`Set-Alias`・`New-Alias`・`sal`・`nal`も拒否）、cmd本文の動的値は拒否（C5不採用）、W4・P6・S9。SSHの存在や接続先による素通しの例外は設けない。検出を保証しない範囲（未知のコマンドの`-c`の2語目以降の削除語、インタープリターのコードなど）は[検出保証の範囲外](../integration.md#検出保証の範囲外)にまとめる。

拒否・許可の正本は`rules.json`の規則表で、行ごとの生成テストと実プロセスの検証の役割は[フックの規則表と検証](../agents/hook-rules-table.md)に置く。
