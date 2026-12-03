# フックのCMD規則（C1〜C8）

[フックのshell解析境界](../design/hook-shell-parsing.md)から分けたCMD本文の判定。実装は`src/rust/protocol/hook/cmd.rs`で、規則IDはこの文書・実装コメント・`rules.json`で揃え、変えるときは3か所を同時に直す。C5は不採用の番号で再利用しない。拒否例・通過例と許容する誤拒否の正本は[規則表](hook-rules-table.md)とする。旧版のR0〜R11は廃止した。

## 原則

- CMDは字句解析を持たず、許可制で読む。本文は`&`・`|`・`(`・`)`・改行で文に分け、削除語・メタ文字・呼び出し先を拒否側へ倒す。cmd.exeが読み直す形を再現しない。
- 自前のCMD解釈は、cmd.exeが実際に走る経路だけに置く。解釈系統は入口で1つに決まり、CMDは他の系統の本文に重ねて読まない。CMDで読む経路は次のとおり。
  - `exec_command`の`shell`が`cmd`、またはWindowsで未知の名前のとき（[入口の規則](../design/hook-shell-parsing.md)）。
  - `cmd`の`/c`・`/k`・`/r`（`cmd /c`）。POSIX・PowerShellの本文の中にある`cmd`も、この規則で読む。
  - `forfiles /c`の本文と、`.bat`・`.cmd`の直接実行。
  - `Start-Process`・`start`が起動する`cmd`。
  - 名前でシェルと分かる位置（`strace cmd /c …`など）の`cmd`。全位置を主として検査する（[POSIX解析](hook-posix-parsing.md#本文を実行するコマンドの表と-c)）。
- cmd.exeはCRを読み飛ばす（`de<CR>l x`は`del x`として動く）ため、本文からCRを除いてから検査する。
- ラッパー（`cmd`・`env`・`pwsh`など）の入れ子は深さを数え、上限（4段）を超えたら`P9`で拒否する。括弧の入れ子の上限は64段（[POSIX解析](hook-posix-parsing.md#失敗は拒否側)）。
- 範囲外は[検出保証の範囲外](../integration.md#検出保証の範囲外)に集約する。

## 規則表

| ID | 規則 |
|---|---|
| C1 | 本文の先頭語が、フックを起動した配置済みCLI（`--cli-executable`）と正規化後に一致し、`&`・`|`による連結がなければ許可する。パスのないprunletや別のパスのprunletは信頼しない |
| C2 | 位置を見ず、本文の全語に削除語（`del`・`erase`・`rd`・`rmdir`と、削除コマンド名の表の`rm`・`Remove-Item`など）があれば拒否する |
| C3 | `^`・`%`・`!`を含む本文を拒否する（cmd.exeが読み直して語を作れるため） |
| C4 | 文ごとの呼び出し。`cmd`の`/c`・`/k`・`/r`（`/cdel`・`;/c`・`x/c`を含む）の後ろを本文として再検査する。スイッチより前の語も、全語をC2・C3で検査する。文の中の`SCAN`の名前（`cmd`・`pwsh`・`powershell`・`sh`・`bash`・`zsh`・`dash`・`forfiles`・`reg`・`start-process`・`saps`）の後ろは、その名前の系統の規則で再検査する |
| C6 | `cmd`・`forfiles /c`の本文に動的な部分があれば拒否する |
| C7 | `.bat`・`.cmd`へ渡す引数が削除語を含めば拒否する（メタ文字だけでは拒否しない） |
| C8 | POSIXの`start`は`$COMSPEC`を実行するため、`COMSPEC`を差し替える形を拒否する。許す値は`cmd`・`cmd.exe`・`Windows\System32\cmd.exe`の絶対パスだけ（`.bat`や任意の場所の`cmd`は不可）。代入（前置・`export`・`env NAME=値`・`for`の変数）に加え、`read`・`mapfile`・`readarray`・`getopts`・`printf -v`の対象、`declare -n`、名前が動的な`declare`も拒否する。実装は`command.rs`の`check_comspec`・`check_comspec_builtin` |

- スイッチ（`/c`・`/k`・`/r`）を認識できない`cmd`（`cmd -c del x`・`cmd /^c"del x"`）は、`cmd`の全引数が本文かもしれないため、動的な部分があればC6で拒否し、なければ全引数をC2・C3で検査する。標準入力の静的な本文があれば、それもC4として再検査し、動的なら`H1`で拒否する。
- C5（cmd本文の動的値を許す案）は採用せず、動的な値は常にC6で拒否する。

## 文の読み方

- 文の区切りは`&`・`|`・`(`・`)`・改行。組み込みコマンドの読みでは`,`・`;`・`=`も語の区切りとし、外部プログラムの読みでは空白区切りのままにして、どちらの読みも検査する。
- cmd.exeはコマンド名を`/`でも区切る（`cmd/cdel x`は`cmd`と`/cdel x`）。文の語は`/`で切る前と切った後の両方で呼び出し先を照合し、どちらかが拒否なら拒否する。
- cmd.exeで括弧が特別なのは文の先頭と括弧塊の中だけで、`pwsh -c [IO.File]::Delete('x')`の括弧は本文の一部になる。そのため`(`・`)`で切った読みと、`&`・`|`・改行だけで切った生の読みの両方で、呼び出し先の後ろを本文として再検査する。組み込み・外部プログラム・生の3通りの読みはそれぞれ独立に最後まで走査し、どれかが拒否なら拒否する。
- `pwsh`のオプションは、値の有無が名前で決まらない別名・未知の名前（`-ep`・`-if`・`-of`・`-CustomPipeName`など）を、値あり・値なしの両方の解釈で本文を解析し、どちらかが拒否なら拒否する（`wrap.rs`の`Arity::Either`）。
- パイプの前が`echo`なら、その引数を後ろの文の標準入力の本文として検査する。それ以外のパイプと`<`は動的な入力として扱う。
- `if`・`for`・`call`・`start`は特別な規則を持たず、文の中の削除語（C2）と呼び出し先で拒否する。`start`・`Start-Process`は[PowerShell解析](hook-powershell-analyzer.md)の管理者起動の固定形と、[許可リストによる昇格](hook-powershell-analyzer.md#許可リストによる昇格)だけを通す。POSIX（Git Bash）の`start`は実体`/usr/bin/start`が`$COMSPEC //c start 引数…`を実行するため、Start-Processではなく`start 全引数`をCMDの本文として検査する（動的な引数はC6で拒否）。

## 管理者起動と信頼

prunletの信頼はC1の一致だけで、`prunlet`のようなパスなしの名前は信頼せず、引数の語は[G1](hook-posix-parsing.md#判定表commandrs)の対象になる。管理者起動（`Start-Process cmd -Verb RunAs`の固定形と、レジストリの許可リストに登録した実行ファイル）の許可は[PowerShell解析](hook-powershell-analyzer.md#管理者起動の固定形)と[許可リストによる昇格](hook-powershell-analyzer.md#許可リストによる昇格)に置く。
