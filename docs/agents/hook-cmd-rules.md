# フックのCMD規則（CMD-R0〜R3・R6〜R11）

[フックのshell解析境界](../design/hook-shell-parsing.md)から分けたCMD規則。IDはこの文書・実装コメント（`src/rust/protocol/hook/`）・テストで揃え、変えるときは3か所を同時に直す。R4・R5は欠番で再利用しない。`CMD-R7`はR7a・R7bの総称。拒否例・通過例と許容する誤拒否の正本はテストとする。

## 原則

- cmd.exeに読み直させる入れ子の入り口（子の`cmd /c`・`/k`・`/r`、外側shellが組み立てるコマンド行、`for /f`のコマンド集合、`.bat`・`.cmd`の直接実行、`Start-Process`・`forfiles /c`）は許可制とし、単純な形で、引用の内外を問わず`&`・`|`を含まず（`2>&1`を除く）`"`が偶数の本文だけを通す（粗い規則）。Prunlet CLIにも特別な通過規則はない。
- 入れ子1段で読むのは本文Bと、`"`で始まるときの外した形Sだけで、検査量は入力長に比例させる。
- 最上位のCMD入力とshell未指定の入力は字句規則（R0〜R3・startの許可リスト）だけで検査し、`cd /d X && git status`などを通す。`^`は一律には拒否しない。
- Windowsのshell未指定入力はCMD・PowerShell・POSIXの全規則で読む。CMD規則は実行名・入れ子の入り口・CMD形の`for`があるときだけ作用させる。範囲外は[検出保証の範囲外](../integration.md#検出保証の範囲外)に集約する。

## 規則表

| ID | 規則 | 実装 |
|---|---|---|
| R0 | CRを引用の内外とも読み飛ばす | `lexer.rs` |
| R1 | `^`+空白・タブとU+180Eで語を切る | `lexer.rs` |
| R2 | 実行名の先頭が`del erase rd rmdir start call`で直後が区切り集合（空白・`/ , ; = . : \ + [ ] (`）なら内部コマンドとする。`if`・`for`は`, ; =`でも切る | `names.rs` |
| R3 | 実行名に`%`・`!…!`・`%名前:`修飾があれば動的な実行名として拒否 | `names.rs`、`inspector/command.rs` |
| R6 | Git Bashの`start`は引数をR8bの値条件で検査し、startの許可リストにかける | `inspector/command.rs` |
| R7a/b | `%名前:…=…`置換が`"`を含む形と`%CMDCMDLINE`を拒否 | `words.rs`、`inspector/mod.rs` |
| R8a | 外側CMDの`cmd`本文B・Sが単純な形でないか粗い規則に当たれば拒否 | `inspector/command.rs`、`words.rs` |
| R8b | 外側POSIX・PowerShellの`cmd`は値が静的で`"`なしを要求し、組み立てた本文をR8aと同様に検査 | 同上 |
| R9 | `for`・`/f`・`'`か`` ` ``が入力にそろう形、`if`条件に`==`以外の`=`が残る形、`call`直後の語の`^`、shell未指定の`if`・`for`・`call`代入を拒否 | `inspector/`、`words.rs` |
| R10 | 本文switchのない`cmd`（`/?`を除く）を拒否 | `inspector/command.rs` |
| R11 | `.bat`・`.cmd`の非単純な引数、起動先が`cmd`・`.bat`・`.cmd`か動的な`Start-Process`、`forfiles /c`を拒否（管理者起動の固定形は通す） | `inspector/command.rs`、`shell_helpers.rs` |

## 単純な形

`^ % !`・CR・LF・制御文字・特殊な空白はどこでも禁止し、引用の外では`( ) ; { } | &`も禁止する（`2>&1`は許す）。導入先のパスに`( ) ; { } &`・`"`があるとcmd経由の呼出しは拒否されるため、PowerShellから直接起動する。

## startの許可リスト

`start`は子が`cmd /K`で読み直すため、元の文字列から次の`&`・`|`・改行までを取り直し、引用の外に`^ % ! , ; = ( ) { } < >`がなく、switchが`start /?`の一覧どおりで、タイトル・実行名が単純な語の文だけを解析し、残りは拒否する。
