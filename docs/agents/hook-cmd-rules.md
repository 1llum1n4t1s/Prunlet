# フックのCMD規則（CMD-R0〜R3・R6〜R11）

[フックのshell解析境界](../design/hook-shell-parsing.md)から分けた、cmd.exeの読みに合わせたCMD規則の一覧。規則のIDは、この文書・実装コメント（`src/rust/protocol/hook/`のテスト以外）・テストで共通にする。IDを足す・変えるときは3か所を同時に直す。R4・R5は欠番とし、再利用しない（以前の再現方式の規則で、許可制へ移した際に削除した）。

## 原則

- cmd.exeに文字列を読み直させる入れ子の入り口（子の`cmd /c`・`/k`・`/r`、外側のshellが組み立てるコマンド行、`for /f`のコマンド集合、`.bat`・`.cmd`の直接実行、`Start-Process`・`forfiles /c`）は許可制にする。通すのは「単純な形」で、引用の内外を問わず`&`・`|`を含まず（`2>&1`を除く）`"`の数が偶数の本文だけである（粗い規則）。配置済みのPrunlet CLIにも特別な通過規則はなく、読み直し後の文字列を再現して個別に検査しない。すり抜けごとに再現処理を足す方式をやめるためである。
- 許可制の検査量は入力長に比例させる。入れ子の1段で読むのは本文Bと、`"`で始まるときの外した形Sの2つだけで、組み立て直しや再検査を重ねない。
- 最上位のCMD入力とshell未指定の入力は、従来の字句規則（R0〜R3・start許可リスト）だけで検査する。`cd /d X && git status`・`dir | findstr x`・`echo %PATH%`のような実用的な1行を通すためである。`cmd /c`は最初のLFより後ろを実行せず、`%`も読む時点で一度だけ展開するため、同じ入力で設定した変数が後ろへ効く経路は、入れ子の`cmd`・`start`・`call`の実行名だけであり、これらはR3・R8・start許可リストが塞ぐ。
- `^`を一律に拒否する規則は置かない（`git show HEAD^`・`grep '^foo'`・`${x^^}`を誤拒否しないため）。入れ子の本文では`^`を単純な形の外として拒否する（R8a）。
- Bashは常に`Mode`なしで検査し、Windowsではshell指定なしの入力をCMD・PowerShell・POSIXの全規則で読み、どれかで検知すれば拒否する（`sh`・`bash`もWindowsでは不明扱い）。CMD規則は、実行名の語、入れ子の入り口、CMD形の`for`がある場合に限って作用させ、POSIX・PowerShellの構文を巻き込まないようにする。
- 既存の`start`の許可リスト（[設計](../design/hook-shell-parsing.md)）は変えない。
- 検出を保証しない範囲（`schtasks /tr`・`runas`・`wmic`・`psexec`・`conhost`・`wt`・`xargs`・`find -exec`、拡張子なしの名前、`.bat`の中身、入力の外で定義された環境変数、`cmd /c`以外で複数行を実行するホスト、`!CMDCMDLINE`）は[検出保証の範囲外](../integration.md#検出保証の範囲外)に集約する。

## 規則表

| ID | 適用位置 | 規則 | 実装 |
|---|---|---|---|
| CMD-R0 | CMD規則の字句すべて | `\r`（CR）を引用の内外を問わず読み飛ばす（cmd.exeは全CRを除く）。語の位置は元の位置のまま。`start`の文の単独CR拒否（許可リスト(4)）は安全側で残す | `lexer.rs` |
| CMD-R1 | CMD規則の字句 | `^`の直後が空白・タブなら語を切る（退避した空白は区切りのまま）。それ以外の`^X`は従来どおりXを文字として残す。U+180E（モンゴル語母音分離符）も、cmd.exeが区切りとして読むため空白として扱う（実行名の位置で区切るのはU+180Eだけと確認済み） | `lexer.rs` |
| CMD-R2 | 実行名の語（先頭の`@ , ; =`を除いた後） | 先頭の英字列が内部コマンド`del erase rd rmdir start call`で、直後が区切り集合D（空白・タブ・`/ , ; = . : \ + [ ] (`）ならその内部コマンドと判定する。削除名なら検知し、`start`なら許可リストへ回す（区切りの直結は許可リスト(3)で拒否）。`=`は従来の明示条件を維持する。`if`・`for`は直結した`, ; =`でも名前を切る（`if,1==1 del x`・`for,/f`。`.`・`/`では切らない）。D外（`" ' ` ) ~ @ # $ - _ { } ! &`・数字）では切らない | `names.rs` |
| CMD-R3 | 実行名の語 | 名前部分（最後の`\`・`/`より後）に、直後に文字が続く`%`か`!…!`があるか、語全体に`%名前:`の修飾（`%COMSPEC:\=\%`）があれば、動的な実行名として拒否する（`call`の直後に`^`を含む形は、R9が先に拒否する）。引用された空白入りの語も除外しない（`"%COMSPEC% "`）。単独・末尾の`%`、`{}`に隣接した語、`set`の値の続き（`;`で割れた`set PATH=C:\x;%PATH%`の後ろ）は通す | 判定は`names.rs`、適用は`inspector/command.rs` |
| CMD-R6 | POSIX規則（Windows） | 実行名のleafが`start`（大小無視）なら、`/usr/bin/start`が`cmd.exe`の内部`start`へ引数を渡すため、引数をR8bの値の条件（静的で、`"`を含まず、禁止文字を引用の外として当てて通る）で検査し、組み立てた`start <引数>`をstart許可リストにかける（`//x`は`/x`）。値の条件に当たらない引数（`&`を含むURLなど）は拒否する | `inspector/command.rs` |
| CMD-R7a | CMDの文字列 | 連続する`%`の間が`名前:…=…`の置換の形で`"`を含めば拒否する（`%OS:"=%`）。展開が引用符を作ると、フックの引用の読みとcmd.exeの読みがずれるため | `words.rs`、`inspector/mod.rs` |
| CMD-R7b | CMDの文字列 | `%CMDCMDLINE`（大小無視）を含めば拒否する。実行中のコマンド行そのものを取り込むため | `words.rs`、`inspector/mod.rs` |
| CMD-R8a | 外側がCMDの`cmd /c`・`/k`・`/r` | 本文Bを元の文字列から取る（本文switchの直後から、外側の読みで引用の外にある最初の`&`・`\|`・LFまで。`<&`・`>&`の`&`は除く。語列が空でも取る）。Bと、Bが`"`で始まるときの最初と最後の`"`を外した形Sが、どちらも単純な形でなく、または粗い規則に当たれば拒否する。粗い規則は、引用の内外を問わず`&`か`\|`を含む（`2>&1`の形は除く）か、`"`の数が奇数であること（文字の有無だけで判定し、引用の解釈には立ち入らない）。単純な形は下の節。開始位置を確定できなければ拒否する。単純な形ならB・Sを既存のCMD規則で検査する | `inspector/command.rs`、`words.rs` |
| CMD-R8b | 外側がPOSIX・PowerShellの`cmd /c` | 本文switchより後ろの各値（リダイレクトを除く）が静的で、`"`を含まず、禁止文字を引用の外として当てて通ることを要求する。POSIXの動的な語・ブレース展開、PowerShellの`$`・`@`・退避・`--%`を含む値は拒否する。通った値は、空・空白・タブを含む値を`"…"`で囲んで1つのコマンド行に組み立て（pwshは空の値を落とす）、B・SをR8aと同じ単純な形の条件・粗い規則とCMD規則で検査する | `inspector/command.rs`、`words.rs` |
| CMD-R9 | `for /f`のコマンド集合と`if`の直結 | 粗い規則で拒否する。CMDの読みで、入力全体のどこかに次の3つがそろえば、文・区切り・順序・`in`や`do`の位置を問わず、本文を読まずに拒否する。(a) `^`を除き、区切り（空白・`, ; =`・タブ・`/`・U+180Eなど）で割った部分のどれかが`for`（大文字小文字を問わない。`f^or`も含む）、(b) `/f`（`^/f`・`/F`も含む。`/`の直前（`^`を除く）がASCIIの英数字・`_`・`.`・`-`以外の`/f`を数え、引用を含む語の`/f`はすべて数える。引用なしの`/tmp/f`のような経路の末尾は数えない）、(c) `'`か`` ` ``。`(^'del x^')`も拒否する。`if`の条件の範囲（`/i`・`not`を除いた後、`exist`・`defined`・`errorlevel`は2語、`==`は直結形か分かれた形、`equ`などの比較演算子は3語）で、`==`を取り除いた後に引用の外の`=`が残れば拒否する（`if 1==1=del x`・`1==1=^del`・`if 1 == 1=del x`・`if 1 equ 1=del x`・`if exist a=del x`・`if defined a=del x`・`if errorlevel 0=del x`）。cmd.exeが`=`を区切りとして読み実行名の位置が変わるためである。shell未指定のとき、名前が`if`・`for`・`call`のPOSIX代入（`call=^^^del x`・`if=1==1 del x`）も拒否する（bash指定のときは代入として通す）。`call`の後ろに`;`で文が続き、その次の実行語が`^`で始まる形も拒否する（`call_pending_rejects`）。`;`の前の文が`if`で終わる形（`@ if ;1==1 del x`）は、次の文に`if`を前置きして追加で検査する（`for`が要るときも同じ。`if_pending`）。`call`の直後の語に`^`があれば、call の読み直しで実行名が変わるため拒否する（`call ^^^del x`・`call %^COMSPEC% /c del x`。実装は`cmd_exec_position`）。`if,1==1 del x`のように`if`へ直結した残りは、字句解析し直して`if`の後ろへ並べ、条件の後ろの実行名を検査する。並べ直せない形（`(`など）は拒否する | `inspector/mod.rs`、`inspector/command.rs`、`words.rs` |
| CMD-R10 | `cmd`の呼出し | 本文switch（`/c`・`/k`・`/r`）のない`cmd`（`echo ver \| cmd`・`cmd < x.txt`・`start cmd`）は標準入力から命令を読むため拒否する。`/?`だけは通す。外側がCMD以外のときはWindowsだけに当てる | `inspector/command.rs` |
| CMD-R11 | 起動の入り口 | `.bat`・`.cmd`の直接実行（外側がCMD以外。CreateProcessが`cmd /c`で読み直す）は、引数が単純な値でなければ拒否する。PowerShellの`Start-Process`・`start`・`saps`は、起動するファイル（`-FilePath`などの名前付きの起動先。なければ位置引数のどれか）の名前の末尾が`cmd`・`cmd.exe`・`.bat`・`.cmd`なら拒否する（比べる前に、末尾の`.`・空白・``・`/`を変化がなくなるまで落とす。`cmd.exe.`・`'cmd.exe '`・`x.bat.`・`cmd.exe.`・`cmd.exe`。共通パラメーターの値`-ea 0`などで位置がずれるため、名前付きの起動先がないときは位置引数すべてを見る）（管理者起動の固定形は通す）。起動するファイルは`-FilePath`・`-Path`・`-PSPath`とその省略形、`-名前:値`のコロン形でも読み、引用を外して比べる。位置引数・名前付き値のどちらでも、語に`$ ( ` @ {`を含めば拒否し、コロン形の値が空（`-FilePath:`）の場合、値がない場合、起動先がない場合（`Start-Process -Wait`）も拒否する（`-ArgumentList`の値は対象外。管理者起動の固定形は通す）。`forfiles`の`/c`・`-c`は拒否する | `inspector/command.rs`、`shell_helpers.rs` |

実装コメントとテストが書く`CMD-R7`は、R7a・R7bの総称である。R4・R5は欠番とする。

## 単純な形

R8a・R8bの「単純な形」は、読み1つ（B・S）について次の文字の有無だけを調べる（入力長に比例する）。

- どこでも禁止: `^`、`%`、`!`、CR、LF（引用の中も）、タブ以外のC0制御文字、DEL、特殊な空白（U+0085・U+00A0・U+1680・U+180E・U+2000〜U+200A・U+2028・U+2029・U+202F・U+205F・U+3000・U+FEFF）。
- 引用の外で禁止: `( ) ; { } |`と`&`（`<&`・`>&`の直後が数字の`2>&1`形は許す）。`; { } ( )`を禁止するのは、フック独自の文境界を本文が越えないようにするためである。
- 許す: 上記以外。`< > , = @ '`、非ASCII、引用の中の`& | ( ) ; { } < >`を含む。単純な形の中でも、削除名は既存のCMD規則（R2など）で拒否する。

正規のPrunlet CLIに特別な通過規則はない（以前のR8cは削除した）。現在の登録パス（`C:\Users\IMT\AppData\Local\PrunletApp\current\prunlet.exe`）は、単純な形と粗い規則を満たすので通る。導入先のパスに`( ) ; { } &`・`"`があると、cmdを経由した呼出しは拒否される。空白・`, =`は引用の中なら通る（空白だけでは拒否されない）。

## 例

文字列はテストと同じ形で書く。`\r`はCR（0x0D）、`\u{180e}`はU+180Eを表す。拒否は規則を明示した検査（Windowsでは多くが`Bash`でも）で拒否される入力、通過は同じ検査で通る入力である。

### CMD-R0

- 拒否: `d\re\rl x`・`del\r x`・`cmd /c "de\rl x"`
- 通過: `echo a\r`・`echo \r\r x`

### CMD-R1

- 拒否: `del^ C:/x/y`・`rd^ /s^ /q x`・`cmd //d //c "del^ C:/x/y"`・`del\u{180e}x`
- 通過: `git show HEAD^`・`git log HEAD^..main`・`echo a^ b`

### CMD-R2

- 拒否: `del.x`・`RD[`・`rmdir\x`・`start.exe del x`・`start: del x`・`start+ del x`・`if,1==1 del x`
- 通過: `delete.x`・`rdx:y`・`call.bat`・`call C:/x/y.cmd`

### CMD-R3

- 拒否: `%COMSPEC% /c del x`・`for %i in (del) do %i x`・`call %COMSPEC% /c del x`・`%COMSPEC:\=\% /c del x`・`"%COMSPEC% " /c del x`
- 通過: `echo 100%`・`ls | % Name`（PowerShellの`%`）・`set PATH=C:\x;%PATH%`・`echo %X%`

### CMD-R6

- 拒否（Git Bash）: `start '' del C:/x/y`・`start '' cmd /c del x`・`start //b '' del x`・`start "$x" notepad`・`start "" "https://x/?a=1&b=2"`
- 通過（Git Bash）: `start '' notepad.exe`

### CMD-R7a

- 拒否: `echo %X:"=%`・`echo %X:"=%del x`
- 通過: `echo %X:~0,1%`・`echo %X:a=b%`

### CMD-R7b

- 拒否: `echo %CMDCMDLINE%`・`echo %CMDCMDLINE:~-7,6% "&del y"`

### CMD-R8a

- 拒否: `cmd /c echo a^&b`・`cmd /c echo %X%`・`cmd /c (del x)`・`cmd /c de^l x`・`cmd /c echo a;b`・`cmd /c "echo a & del x"`・`cmd /c echo ^"x" & del y`・`cmd //c "cd /d C:\x && dir"`・`cmd /c "dir | findstr a"`・`cmd /c "set PATH=C:\a;C:\b"`
- 通過: `cmd /c "echo a b"`・`cmd /c echo hi`・`cmd /d /c dir`・`cmd /c "dir "C:\a b""`

### CMD-R8b

- 拒否: `cmd /c 'echo a&b'`・`cmd /c 'dir "C:\a b"'`・`cmd /c dir $HOME`（PowerShell）・`cmd //c /usr "a b&del y&rem"`（Git Bash）
- 通過: `cmd //c 'echo hi'`（Git Bash）・`cmd /c 'echo hi'`（PowerShell）

### CMD-R9

- 拒否: `for /f %i in ('echo A^&del y') do echo %i`・``for /f "usebackq" %i in (`echo A^&del y`) do echo %i``・`for/f %i in ('del x') do echo %i`・`call ^^^del x`・`call %^COMSPEC% /c del x`・`if 1==1=del x`・`for /f %i in (;'echo A^&del y') do @echo %i`・`for /f "tokens=*" %i in ('git rev-parse HEAD') do @echo %i`
- 通過: `for /f %i in (a.txt) do echo %i`・`for /f %i in ("a b") do echo %i`・`for %i in (a b) do echo %i`

### CMD-R10

- 拒否: `cmd /d`・`echo ver | cmd`・`cmd < x.txt`・`start cmd`
- 通過: `cmd /?`

### CMD-R11

- 拒否: `forfiles /c "cmd /c echo @file"`・`x.bat 'a&b'`（PowerShell）・`Start-Process cmd.exe`（PowerShell）・`Start-Process cmd -ArgumentList '/c del x'`（PowerShell）・`Start-Process -FilePath:(Get-Command cmd) -ArgumentList '/c del x'`（PowerShell）・`./b.bat "50%"`（Git Bash）
- 通過: `./b.bat a b`・`Start-Process notepad.exe`（PowerShell）

正規のPrunlet CLI呼出し（`cmd.exe //d //c "<prunlet.exe> --config <config> delete --recursive --paths-file <json>"`と`call`付き）は、導入先が単純な形と粗い規則を満たす限り通る。管理者起動の固定形`Start-Process -FilePath cmd.exe -Verb RunAs …`は、R11が通す。必須無害入力はR8aだけで通る。

## 許容する誤拒否

次の入力は、許可制のために新しく拒否される。これ以外の新しい誤拒否を許さない。基準（許可制へ移す前の実装）との差分比較は、拒否理由の規則IDで次の分類に振り分け、一覧外を0件にする。

1. 入れ子の`cmd`の本文（R8a・R8b）: 本文に`& && | ( ) ; ^ % !`のいずれかを引用の外に含む形。`cmd //c "cd /d C:\x && dir"`・`cmd /c "dir | findstr a"`・`cmd //c "echo %PATH%"`・`cmd //c dir "C:\Program Files (x86)"`・`cmd /c "set PATH=C:\a;C:\b"`・`cmd //c ver; echo $?`（`&&`か改行で書けば通る）・PowerShellの`cmd /c 'dir "C:\a b"'`（値に`"`）・shell未指定とGit Bashでも同じ語を読むため、`cmd /c echo $HOME`と`cmd /c 'dir "C:\a b"'`（POSIXの動的な語、`"`を含む値）・`cmd //c "echo hi!"`。for文の後ろに置いた形（`for i in 1 2; do echo $i; done; cmd //c "echo %PATH%"`）も同じ分類である。
2. Git Bashの`start`（R6）: `start "" "https://x/?a=1&b=2"`のように、引数の値が`&`などを含む形。
3. `for /f`のコマンド集合（R9）: `for /f "tokens=*" %i in ('git rev-parse HEAD') do @echo %i`。
4. 本文switchのない`cmd`（R10）: `echo ver | cmd`・`cmd < s.txt`・`start cmd`。
5. 起動の入り口（R11）: Git Bashの`./b.bat "50%"`、shell=pwshの`Start-Process cmd`（管理者の固定形以外）、`forfiles /m *.log /c "cmd /c echo @file"`。
6. 引用符を作れる置換・`%CMDCMDLINE`（R7）: `for %p in ("%PATH:;=" "%") do echo %p`、Git Bashの`printf '%s:a="%s"'`（shell未指定ではCMDの候補解釈でも読むため）。
7. 実行名が`start.*`・`call.*`・`del.*`で始まる語（R2）。
8. 実行名の位置に`%X%`形を中に含むPowerShell・POSIX構文の語（R3）。bash・shell未指定・cmd形で投げた`[regex]::Match('a%b%c', …)`など。`"%COMSPEC%" /c del x`や`a%X%`形の攻撃と区別できないため。

粗い規則と導入先のパスに関する差分（許可制の設計からの変更点）:

- 粗い規則（R8a・R8b）により、入れ子の本文の引用の中に`&`か`|`がある形（`delete "a&b"`など）と、`"`の数が奇数の形は拒否する。`( ) ; { } &`や`"`を含む値（導入先のパスを含む）も、cmdを経由した呼出しでは拒否する（空白・`, =`は引用の中なら通る）。その場合はPowerShellから直接起動する。現在の登録パスは影響を受けない。
- R9は、入力のどこかに`for`と`/f`と`'`か`` ` ``がそろう形を、`for /f`の構文でなくても拒否する（`echo for & echo /f it's`・`echo for /f 'x'`・`for /f %i in (a.txt) do echo it's`・複数行の入力の別の行にあるそれぞれ）。
- R9は、`echo "for" & dir /f & echo 'a'`のように、`for`・`/f`・`'`が別々の文にあるだけの形も拒否する（粗い規則のため、種類として許容する）。
- R9は、末尾が`if`の文に`;`で続く文（`if ;…`）を、`if`を前置きして読むため、前置きすると拒否される文（`@ if ;1==1 del x`）を拒否する。
- R9は、`if`の条件の範囲に`==`を除いた後も引用の外の`=`が残る形を拒否する（`if "%a%"=="b=c" echo x`・`if "a=b"=="c" echo x`・`if exist a=b echo x`も拒否される）。
- R9は、`call`の後ろの`;`の直後の実行語が`^`で始まる文を拒否する（無害でも拒否）。shell未指定（Bashツール以外でshellがない入力）の`call=1`も拒否する。Bashツールの`call=1`は通す。
- R9は、shell未指定の`if=1`・`for=x`・`call=x`のような名前の代入を拒否する。
- R11は、語に`$ ( ` @ {`を含む`Start-Process`の起動先（`Start-Process (Get-Command cmd)`・`-FilePath:(Get-Command cmd)`）、値が空のコロン形、起動先のない`Start-Process -Wait`を拒否する。
- R9は、`call`の直後の語に`^`がある形（`call ^x`）を、`call`の読み直しで実行名が変わるため拒否する。無害な`call ^x`も拒否される。
- R11は、名前付きの起動先がない`Start-Process`で、位置引数のどれかの末尾が`cmd`・`.bat`・`.cmd`なら拒否する。`Start-Process notepad cmd`・`Start-Process notepad x.cmd`のように、起動先でない引数でも拒否される。
- R11は、末尾の`\`・`/`・`.`・空白を落として`cmd`・`cmd.exe`・`.bat`・`.cmd`になる起動先（`Start-Process cmd\`）を、実際に起動できなくても拒否する。
- `.bat`・`.cmd`の直接実行のR11は、引数が単純な値でないときだけ拒否する。
- PowerShellの値は`$`・語頭の`@`（長さ2以上の語）・退避を含むと動的として拒否する（R8b）。`cmd /c echo a@b`は通る。

承認済みの許容: shell=pwshの`cmd /c if ""=="" del x`は、基準では拒否していたが許可に変わる。pwshが`"`を消費して`if == …`になり、cmd.exeが構文エラーにするため無害である。

許可に変わるもの: 同じ行での`set`と参照（`set X=a & echo !X!`・`set X=1 & echo %X%`）。遅延展開は語の切り分けの後に行われ、`call`の読み直しは`&`と`|`を実行せず、実行名の位置に置けばR3が拒否するためである。

## startの許可リスト

実行名の位置の読み飛ばしの繰り返しは、内部コマンド`start`（大文字小文字を問わず、`@`・`(`・`if`・`for … do`・`&&`・`|`・`call`・`cmd /c`の後ろ。経路形式は除く）も剥がす。cmd.exeの`start`は内部コマンドを`cmd /K`で実行し、`^`・`%`・`!`・`, ; =`などを子が読み直すため（`start /?`）、語列から後続の実行を再現できない。そのため`start`は、単純な形だけを解析する許可リスト方式で読み、それ以外は検査不能として拒否する。文は、フックの語列ではなく元の文字列から、`start`の語から引用の外にある次の`&`・`|`・改行（または末尾）まで取り直す。フック独自の文境界`; ( ) { }`では切らない（cmd.exeは切らず、`start ; /b del x`・`start echo a ; A^&del y`の後続も同じ文に含まれる）。許可リストの条件は次のとおり。

1. 文中の引用の外に`^ % ! , ; = ( ) { } < >`と、空白・タブ以外の空白・制御文字がない。引用の中は`% ! ^`と改行がない（`,` `;` `=` `(` `)`などは引用の中なら許す）。引用は閉じている。
2. 語の区切りは空白とタブだけ。
3. `start`の直後は文末・空白・タブ・`/`（`start/b`のswitch直結）だけで、`start,`・`start;`・`start=`は拒否する。
4. switchは`start /?`の一覧（値を次の語に取る`/D`・`/NODE`・`/AFFINITY`・`/MACHINE`と、値が直結した`/D<path>`）だけで、未知のswitchと値を欠いたswitchは拒否する。引用が直結したswitch（`/D"C:\a b"`）は読まず拒否する。値を取るswitchの値の語が引用の外の`/`で始まる形（`start /D /D . del x`・`start /node /D . del x`）は拒否する（cmd.exeは値を空とし、その語を次のswitchとして読む）。`start`の文の範囲内とその終端にある単独のCR（直後がLFでない`\r`）は、引用の内外とも拒否する（cmd.exeは取り除くため語の切れ目を確定できない。CMD-R0は読み飛ばすが、この拒否は安全側で残す）。文末のCRLFは改行として扱う。
5. タイトル・実行名は、`"…"`の1語か引用を含まない語で、引用が語の途中にある形（`"t"cmd`・`a"b"`）は拒否する。
6. 実行名より前の語（switch・switchの値・タイトル）は、引用の外に語頭以外の`/`がない。cmd.exeはswitchの読みで語の途中の`/`でも区切るが、フックの語は区切らないため、`start /dX/d Y del z`・`start /d X/d Y del z`・`start /node 0/d Y del z`・`start /min/d`・`"t"/d`は拒否する。引用の中の`/`は区切られないため通り（`/D "C:/w"`）、`/D`の値に`/`を含む引用なしのパス（`/D C:/w`）は拒否になるので、`\`で区切るか引用する。
7. フックの語列の語数が取り直した文の語数と違えば、安全側に拒否する。

実行名の語が`"`で始まる場合は、子の`cmd /K`が`cmd /c "…"`と同じく最初と最後の`"`を外して読むため、実行名の語の先頭から文末までを、最初と最後の`"`を外した形でも検査し、検知すれば拒否する（`start "" "echo" a" & del "y`）。引用の偶奇が合わず文が閉じない形は(1)で拒否する。`start "" "C:\Program Files\a.exe" "file name.txt"`は通る。許可リストに当てはまった文は、switchと最初の引用された語（タイトル）を読み飛ばした後続を実行名として従来どおり検査する（`start "" /b del x`・`start cmd /c del x`）。後続がなければ（`start`・`start "title"`）通す。引用の外に`=`を含む`start https://example.com/?a=1`は拒否になるため、引用する（`start "" "https://example.com/?a=1"`）。`start "My App (x86)" "C:\Program Files (x86)\a.exe"`は通る。`start`と直後の区切りが引用の外にあるときだけ`start`として扱い、区切りなしで引用が直結する`start"t" x`は`start`として扱わない。`start.exe`・`start:`・`start\`・`start+`はCMD-R2で`start`とし、(3)で拒否する。引用された`"start"`は`start`として扱わない。1文の中で`start`を連ねて評価し直す回数は固定の上限で抑える。EncodedCommandとPowerShell規則の`start`（`Start-Process`のalias）はこの規則を当てない（非strictの`Start-Process`は、起動先が`cmd`・`.bat`・`.cmd`ならCMD-R11で拒否する）。`cmd`の本文が`"`で始まる場合、cmd.exeは条件を満たさない限り最初と最後の`"`を外すため（`cmd /?`）、入れ子のR8aは外した形も読み、どちらかが単純な形でなければ拒否する。

## 扱わないもの

- D（Git Bash形`start //b x`の拒否）: 直さない。cmd.exeが`//b`をどう読むかを確定できないため、安全側で拒否する。Git Bashでは`cmd //c "start /b x"`と書く。
- G（PowerShellの連鎖代入`$a=$b=…`）: 直さない。代入の段ごとに深さを1ずつ増やし、深さ4を超えれば拒否するため、検査量は連鎖長の二乗にならない。最大長（1,048,576文字）の連鎖入力で10秒未満に終わることを性能入力で確かめる。
