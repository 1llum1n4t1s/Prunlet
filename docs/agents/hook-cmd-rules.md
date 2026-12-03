# フックのCMD規則（C1〜C8）

[フックのshell解析境界](../design/hook-shell-parsing.md)から分けたCMD本文の判定。実装は`src/rust/protocol/hook/cmd.rs`で、規則IDはこの文書・実装コメント・`rules.json`で揃え、同時に直す。拒否例・通過例と許容する誤拒否の正本は[規則表](hook-rules-table.md)とする。

## 原則

- CMDは字句解析を持たず、許可制で読む。削除語・メタ文字・呼び出し先を拒否側へ倒し、cmd.exeが読み直す形を再現しない。
- CMDで読むのはcmd.exeが実際に走る経路だけで、解釈系統は入口で1つに決まる。対象は、`exec_command`の`shell`が`cmd`またはWindowsで未知の名前（[入口の規則](../design/hook-shell-parsing.md)）、他の系統の本文の中を含む`cmd /c`・`/k`・`/r`、`forfiles /c`の本文、`.bat`・`.cmd`の直接実行、`Start-Process`・`start`が起動する`cmd`、名前でシェルと分かる位置（`strace cmd /c …`など、[POSIX解析](hook-posix-parsing.md#本文を実行するコマンドの表と-c)）の`cmd`。
- cmd.exeはCRを読み飛ばす（`de<CR>l x`は`del x`）ため、CRを除いてから検査する。
- ラッパーの入れ子は4段を超えたら`P9`で拒否する。括弧の入れ子の上限は64段（[POSIX解析](hook-posix-parsing.md#失敗は拒否側)）。
- 範囲外は[検出保証の範囲外](../integration.md#検出保証の範囲外)に集約する。

## 規則表

| ID | 規則 |
|---|---|
| C1 | 先頭語がフックを起動した配置済みCLI（`--cli-executable`）と正規化後に一致し、`&`・`|`の連結がなければ許可する。パスのない・別パスのprunletは信頼せず、引数は[G1](hook-posix-parsing.md#判定表commandrs)の対象 |
| C2 | 位置を見ず、全語に削除語（`del`・`erase`・`rd`・`rmdir`と削除コマンド名の表の語）があれば拒否する |
| C3 | `^`・`%`・`!`を含む本文を拒否する（cmd.exeが読み直して語を作れるため） |
| C4 | `cmd`の`/c`・`/k`・`/r`（`/cdel`・`;/c`・`x/c`を含む）の後ろを本文として再検査し、スイッチより前の語もC2・C3で検査する。`SCAN`の名前（`cmd`・`pwsh`・`powershell`・`sh`・`bash`・`zsh`・`dash`・`forfiles`・`reg`・`start-process`・`saps`）の後ろは、その系統の規則で再検査する |
| C6 | `cmd`・`forfiles /c`の本文に動的な部分があれば拒否する。C5（動的値を許す案）は不採用で番号を再利用しない |
| C7 | `.bat`・`.cmd`へ渡す引数が削除語を含めば拒否する（メタ文字だけでは拒否しない） |
| C8 | Git Bashの`start`（実体`/usr/bin/start`）は`$COMSPEC //c start 引数…`を実行するため、`start 全引数`をCMDの本文として検査し、`COMSPEC`の差し替え（代入・`read`などの対象・`declare -n`・動的な名前の`declare`）を拒否する。許す値は`cmd`・`cmd.exe`・`Windows\System32\cmd.exe`の絶対パスだけ。実装は`command.rs`の`check_comspec`・`check_comspec_builtin` |

- スイッチを認識できない`cmd`（`cmd -c del x`・`cmd /^c"del x"`）は全引数を本文とみなし、動的ならC6、静的ならC2・C3で検査する。標準入力の静的な本文もC4で再検査し、動的なら`H1`で拒否する。

## 文の読み方

- 文の区切りは`&`・`|`・`(`・`)`・改行。組み込みの読みでは`,`・`;`・`=`も語の区切りとし、外部プログラムの読み（空白区切り）と両方検査する。
- コマンド名は`/`でも区切られる（`cmd/cdel x`）ため、`/`で切る前と後の両方で呼び出し先を照合する。
- 括弧が特別なのは文の先頭と括弧塊の中だけ（`pwsh -c [IO.File]::Delete('x')`の括弧は本文）なので、`&`・`|`・改行だけで切った生の読みでも再検査する。組み込み・外部・生の3通りを独立に走査し、どれかが拒否なら拒否する。
- `pwsh`の値の有無が決まらない別名・未知のオプション（`-ep`・`-CustomPipeName`など）は、両方の解釈で本文を解析する（`wrap.rs`の`Arity::Either`）。
- パイプの前が`echo`ならその引数を後ろの文の標準入力の本文として検査し、それ以外のパイプと`<`は動的な入力とする。
- `if`・`for`・`call`・`start`は特別な規則を持たない。`start`・`Start-Process`で通すのは、[PowerShell解析](hook-powershell-analyzer.md#管理者起動の固定形)の管理者起動の固定形と[静的な絶対パスexeの昇格起動（E2）](hook-powershell-analyzer.md#静的な絶対パスexeの昇格起動e2)だけ。
