# フックのPOSIX解析と判定表

[フックのshell解析境界](../design/hook-shell-parsing.md)から分けた、POSIX本文の解析と、全系統が共有する判定表の詳細。実装は`src/rust/protocol/hook/`の`posix/`・`command.rs`・`wrap.rs`・`ssh.rs`・`model.rs`。旧版の自前字句解析・解釈系統の重ね読み・ヒアドキュメントの個別規則は廃止した。系統は入口で1つに決め（[入口の規則](../design/hook-shell-parsing.md)）、POSIXの本文の解釈は外部の解析器（`brush-parser`）が返したコマンド名と引数を表引きする部分だけを自前で持つ。

## POSIXの解析（posix/）

- bash・sh・zshの本文は`brush-parser`（`=0.5.0`に固定。Dependabotは更新を無視する）の型付きASTを巡回する。構文を読めない入力は検査せず拒否する（`P1`）。語を自前で切る字句解析は持たない。
- `posix/mod.rs`が単純コマンド・パイプライン・複合コマンド・コマンド置換・プロセス置換・算術式・リダイレクトを巡回し、コマンド名と評価済みの引数を判定表へ渡す。`posix/word.rs`は語を評価し、静的に決まる語は値を、決まらない語は番兵（U+E000）入りのテンプレートを返す。入力に番兵そのものがあれば拒否する。`$'..'`（ANSI-C引用）は`posix/escape.rs`が`\xHH`・`\NNN`・`\a \b \e \f \n \r \t \v`・引用符・バックスラッシュの退避を自前で復号し、`\c`・`\u`・`\U`など復号できない形は動的な語として扱い、実行名・本文の位置なら拒否する。
- 変数は定数伝播で追う（`X=rm; $X a`は削除として拒否）。条件分岐・ループ・サブシェル・パイプラインの中の代入と、再代入で値が変わる変数は「決められない」とし、動的な実行名は拒否する（`P6`）。`KNOWN_ENV`の環境変数だけは導入先を問わず安全な位置として扱う。
- `posix/brace.rs`はコンマ形のブレース展開を展開後の語として判定する。展開数が64語を超えたら残りを検査できないため拒否する（`P5`）。
- `posix/stdin.rs`はヒアドキュメント・here-string・パイプ・リダイレクトから、`| sh`・`ssh`・`cmd`・`pwsh`へ流れる標準入力の本文を静的に見積もる。最後の入力リダイレクトが勝つ。静的に決まらない本文がシェルへ流れる形は拒否する（`H1`）。静的な本文は入れ子の本文として再検査する。`printf`の書式と`echo -e`の本文も`posix/escape.rs`で`\NNN`・`\xHH`を復号し、`%s`・`%b`・`%%`以外の変換（幅・精度つきを含む）や復号できない退避を含めば動的として扱う。
- `posix/nested.rs`は、本文を後で実行する形を再検査する。`trap`の本文・`alias`の値・`git`の`alias.*`が`!`で始まる値と`core.pager`など実行される設定値・`find`の`-exec`・`-execdir`・`-ok`・`-okdir`の後ろのコマンドを判定表へ戻し、動的な本文は`P4`で拒否する。本文を別のシェルへ渡すコマンドの表と未知のコマンドの`-c`は[次節](#本文を実行するコマンドの表と-c)に分ける。解釈系統は入口で1つに決まり、POSIXの本文を別の系統で重ねて読むことはない（[入口の規則](../design/hook-shell-parsing.md)）。
- ヒアドキュメントの本文は、シェルや検査対象の標準入力へ流れるときだけ検査する。データだけの本文を一律には拒否しない。`>&-word`のように名前が続くリダイレクトは、bashの読みどおり実行語として検査する。

## 本文を実行するコマンドの表と`-c`

`-c`の意味は名前で決まるため、名前の違いで3通りに読み分ける（`command.rs`の`kind_of`・`nested.rs`）。

- **名前でシェルと分かるもの**: `bash`・`sh`・`zsh`・`dash`・`ksh`・`fish`・`csh`などの`SHELLS`と、名前が`sh`で終わる`LikeShell`（`brush`・`oksh`など）は`-c`の本文を、`pwsh`・`powershell`・`cmd`はそれぞれの系統で、主として検査する。コマンドの引数のどの位置でも（`strace bash -c …`、`strace -o bash bash -c …`）、名前でシェルと分かる語（`is_launch_target`）があれば、その後ろを引数として全位置で同じ扱いで検査する。起動役の名前の表は持たず、標準入力は呼び出し元のものをそのまま渡す。`echo pwsh -EncodedCommand`のような出力だけのコマンド（`echo`・`printf`・`Write-Output`・`Write-Host`）は引数が本文でも起動対象でもないため、この検査に入らずG1だけを検査する。
- **表に載せた本文実行コマンド**: `su`・`runuser`・`sg`・`script`・`flock`（`flock`は`WRAPPERS`の`table`指定）は、`-c`の本文をシェルへ渡す（各manの記載）。オプションの位置や綴りを解釈せず、保守的に次の3つを行う（`nested::table`）。
  - (a) 動的な引数は、一部だけ動的（`-c"r$X"`）でも`P4`で拒否する。
  - (b) 静的な全引数を本文の候補として、POSIXの本文として主で検査する。値そのものと、先頭の`-`・英字・`=`の列の途中や直後から切り出した後ろの部分も候補にする（`-lc'rm -rf x'`・`--session-command=rm x`）。読めない本文は`P1`で拒否する。
  - (c) 全位置から後ろを、コマンドとして判定表へ渡す（`runuser -u u -m -- find . -delete`）。動的な語の位置は(a)で拒否済みなので飛ばす。
  - 例外は1つだけで、`runuser`の先頭が`-u 利用者 --`（`-u利用者`・`--user 利用者`・`--user=利用者`を含む）の形のとき、`--`より後ろは本文をシェルへ渡さないコマンドの直接実行なので、その動的な引数は`P4`にしない（`runuser -u u -- wc -c "$f"`は通る）。先頭の`-u`は他のオプションの値になりえないため、この形に限って位置を読んでも見逃しがない。`su`・`sg`・`script`・`flock`に例外はない。
  - 期待は`su -c "$X"`が`P4`、`su -c 'env -S "$X"'`が`P3`、`su root -c 'eval "rm -rf x $1"'`が拒否、`su -c 'x=rm; $x f'`が拒否（削除語の実行）、`su -c 'echo ok'`が許可。
- **それ以外の未知のコマンド**: `-c`（`-ec`などの結合形、`--command=`、`-c`に空白つきの本文が付いた形を含む）は、ただのオプションとして読む。値が動的なら検査しない。値が静的なら、先頭の語だけを（引用符・ディレクトリ・`.exe`を除いて）削除語と照合し、一致すれば`P2`で拒否する（`nested::dash_c_plain`、語の表は`ssh.rs`の`first_delete_word`）。`wc -c "$f"`・`head -c "$n" x`・`gcc -c "$src"`・`jq -c '.items[]'`は通る。`ionice -c`・`taskset`などの前置コマンドの`-c`も同じ扱いで、本文としては読まない。

既知の限界は次の2つで、[検出保証の範囲外](../integration.md#検出保証の範囲外)にも載せる。

- 未知のコマンドの静的な`-c`は先頭の語だけを見るため、`foo -c 'cd d && rm x'`のように2語目以降にある削除語は見逃す。
- インタープリターのコード（`python -c "os.remove()"`・`node -e`）は、本文として読まないため検査の範囲外である。

## 失敗は拒否側

- 判定は64 MiBスタックの別スレッドで走らせ、`catch_unwind`で捕まえる。panic・スレッド失敗・内部期限（6秒）切れはすべて拒否（`P1`）にし、stdoutは常にJSON1行・終了コード0で返す。
- スタック溢れは捕まえられないため、構文解析の前に括弧・複合コマンドの入れ子を生の文字列で数え、64段を超えたら拒否する（`P9`）。ラッパーの入れ子は4段まで。
- 規則表の各行は拒否の区分（`category`）を固定し、拒否文は区分・規則ID・検知した語・解釈系統（POSIX・PowerShell・CMD）を含む（書式は[連携手順](../integration.md#hookの検査範囲)）。

## 判定表（command.rs）

POSIX・PowerShell・CMDのどの解析も、コマンド名と評価済みの引数をここへ渡す。削除語の表は1つで、系統ごとの別表は持たない。

| ID | 規則 |
|---|---|
| P2 | 実行名の末尾（パスと拡張子を除く）が削除コマンド名（`rm`・`rmdir`・`del`・`erase`・`rd`・`unlink`・`shred`・`rimraf`・`srm`・`Remove-Item`・`ri`・`Remove-ItemProperty`・`rp`・`Clear-RecycleBin`）なら拒否 |
| P3 | `env -S`の本文が動的なら拒否（静的なら本文を再検査） |
| P4 | `sh -c`・`pwsh -Command`・`-EncodedCommand`の本文が動的なら拒否。表に載せた本文実行コマンド（`su`・`runuser`・`sg`・`script`・`flock`）は動的な引数があれば拒否する（[次節](#本文を実行するコマンドの表と-c)） |
| P6 | 実行名が動的なら拒否 |
| P7 | `iex`、動的な引数の`eval`・`source`・`.`を拒否 |
| P8 | 実行名にグロブがあれば拒否 |
| P9 | 入れ子・深さの上限超過を拒否 |
| P10 | `xargs`・`find -exec`の実行先が削除コマンド、または`find -delete` |
| R1 | `reg delete`と、操作が動的な`reg`を拒否 |
| G1 | 未知のコマンドの静的な引数が削除コマンド名と（パスを除いた名前で）一致なら拒否（パラメーター名は対象外）。検索系（`grep`・`rg`・`select-string`・`es`など）の位置引数のパターンは除き、`--pre`・`--pre-glob`の値は対象にする |
| H1・H2 | 標準入力が静的に決まらないシェル入力、`ssh`先の文字列・標準入力の削除語（下記） |

- 前置コマンド（`sudo`・`nice`・`env`・`timeout`・`time`・`exec`・`command`・`nohup`）は、値を取るオプションと`NAME=value`を読み飛ばして実際のコマンドを再検査する。`sudo -s`・`-i`はシェルとして読む。`setsid`・`ionice`・`stdbuf`・`busybox`・`doas`・`pkexec`・`wsl`・`chroot`・`flock`・`builtin`などもラッパーとして読み飛ばして実際のコマンドを再検査し、`watch`・`parallel`・`sudo -s`は本文が静的ならPOSIXとして再検査、動的な語を含めば`P4`で拒否する。`sh`・`ksh`・`fish`など別のシェルの`-c`も本文を再検査し、`at`・`batch`は標準入力を本文として扱う。`xargs`は従来どおり引数に削除語があれば`P10`で拒否し、その後ろをラッパーとして再検査する。
- G1は本人が決めた規則で、`somecmd rm`を拒否し`grep rm file`を通す。語は完全一致に加え、パスのbasenameでも照合する（`/bin/rm`）。`-c`の値は未知のコマンドのただのオプションとして読む（上の節）ため、`wc -c *.md`は通る。PowerShellの`Set-Alias`・`New-Alias`・`sal`・`nal`は引数にかかわらず拒否し、`alias:`・`function:`のパスを読み取り系以外のコマンドが引数に取る形もG1で拒否する（[PowerShell解析](hook-powershell-analyzer.md)）。`prunlet`はパスのない名前を信頼しないため、G1で拒否される。信頼は`--cli-executable`と正規化後に一致するパスだけ（[CMD規則](hook-cmd-rules.md)のC1、POSIXでは実行名の一致）。

## ラッパー（wrap.rs・ssh.rs）

- `bash`・`sh`・`zsh`・`dash`の`-c`本文、`-s`の標準入力は入れ子のPOSIX本文として、名前でシェルと分かる位置（`bash`・`pwsh`・`cmd`など）にあるものと同じく主で再検査する。`pwsh`・`powershell`の`-Command`・`-File`・標準入力・`-EncodedCommand`（綴りの短縮・`/`・全角ダッシュ・`:`直結を含む）は復号して[PowerShell解析](hook-powershell-analyzer.md)へ渡す。`cmd`は[CMD規則](hook-cmd-rules.md)、`Start-Process`は管理者起動の固定形だけを通す。
- `ssh`先の文字列は、リモートの解釈系統を決められないため解析せず、削除語（`rm`・`rmdir`・`del`・`erase`・`rd`・`unlink`・`shred`・`rimraf`・`srm`）を字句検査して拒否する（`H1`・`H2`）。引用・退避・波括弧を外した形（`r""m`・`{rm,x}`）でも検査し、`ri`・`rp`は誤検出が多いため含めない。ssh先への素通しの例外は設けない。
