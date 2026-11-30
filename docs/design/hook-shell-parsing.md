## フックのshell解析境界

`protocol::hook`は`Bash`・`exec_command`・`functions.exec_command`のコマンド文字列を検査する。`exec_command`系の明示的な`tool_input.shell`がPowerShellまたはCMDなら、その文字列規則を選ぶ。shell未指定・未知・Posix系の指定、および`Bash`ではCMD・PowerShell・Posixの複数規則で検査する。未知shellをCMDで実行するWindowsホストがあるため、tool名やshell名だけからPosix実行とは推測しない。静的なshell wrapperのコマンド本文も再帰検査し、認識したPowerShell・CMDのwrapperには対応する規則を使う。静的wrapperの入れ子が深さ上限を超えたら、shell規則によらず拒否する。

実装は`src/rust/protocol/hook/`に責務別のファイルで分ける（字句解析`lexer.rs`、検査器`inspector/`、単体テスト`tests/`など）。拒否理由の検知情報と解析中のshell規則は要求ごとの`Inspector`に保持する。検知した命令・オプションと、その検知に使ったshell解釈を応答へ含め、検査不能な入力には原因を返す。shell未指定・未知の場合は候補の解釈であることを明示し、ローカル削除と断定しない。検知していない拒否は、原因と書き換え方だけを短く返す。応答形式は[連携手順](../integration.md#hookの検査範囲)を参照する。

POSIX規則と非strictのPowerShell規則は、字句解析を新旧2系統の読みで行い、どちらかで検知すれば拒否する。新しい読みの誤りで従来検知できた削除を見逃さないためである。字句規則（コメント・`${…}`・ブレース展開・ヒアストリングなど）は[フックのPOSIX・PowerShell字句解析](../agents/hook-posix-lexing.md)を参照する。実行名の前のリダイレクトの読み飛ばしと、データと確定できるヒアドキュメント本文の扱いは[フックのリダイレクトとヒアドキュメントの解析](../agents/hook-redirect-heredoc.md)を参照する。削除と無関係な定型構文は、検査不能として一律に拒否せず、データと確定できる範囲だけを読み飛ばす。

CMD規則では`#`をコメントとして扱わず、後続のコマンド区切り以降も検査する。静的な`IF`は`/i`・`not`、`exist`・`defined`・`errorlevel`・`cmdextversion`、`==`と`EQU/NEQ/LSS/LEQ/GTR/GEQ`の条件直後のコマンドを検査し、条件の真偽は評価しない。括弧なしの`do`・`else`の直後も検査する。`cmd`のswitchは先頭`/`の重複（Git Bashの`//c`等）と大文字小文字を正規化し、`/C`・`/K`・`/R`、連結形、switchに直結した本文を読む。本文より前の未知switchは検査不能として拒否する。実行名の位置では、リダイレクト・接頭辞の記号（`@ , ; =`）だけの語の読み飛ばしと、`do`・`else`・`call`の除去を、変化がなくなるまで繰り返す（`call >nul del x`・`@ del x`）。繰り返しは語数と固定の上限で抑え、再帰しない。

cmd.exeに読み直させる入れ子の入り口は、読み直し後を再現せず「単純な形」だけを通す許可制とし、最上位のCMD入力は字句規則で検査する。規則IDと条件は[フックのCMD規則](../agents/hook-cmd-rules.md)に集約する。
PowerShellのEncodedCommandの復号本文（strict検査）では、`Start-Process`（alias `start`・`saps`）は原則拒否し、共通指示が定める管理者CMD起動の固定形だけを許可リストで照合して通す。起動先は静的な`cmd.exe`、引数は配置済みCLI・同じ設定・限定文字の引数・`.json`出力先に全体一致する単一の文字列とし、CMDの演算子・引用・展開を持ち込めない形にする。これは起動制御だけの例外で、実削除は起動先CMD内のCLIが行う。固定形は[連携手順](../integration.md#sandboxとゴミ箱へのアクセス)に集約する。非strictの`Start-Process`は認識したwrapperに含まれず、起動先・引数の検査は保証外とする。

単独の静的な`pwsh -NoProfile -EncodedCommand <canonical UTF-16LE Base64>`は復号してPowerShellとして限定検査し、未対応の動的呼出し・展開・別shell等は拒否する。変数・プロパティ参照・数値添字だけの`"$(...)"`と、静的な`.ps1`を`-File`で実行するpwshだけを通す。復号本文の完全な単引用リテラルを使った`&`呼出しは実行名へ戻して同じ削除・wrapper検査へ渡す。ヒアストリングは行頭の終端までを文字列として読み、終端前後のローカルコマンドを検査し、不正・未終端のものは拒否する。代入右辺、`return`・`throw`・`exit`の後続、dot呼出しの実行名は、PowerShell規則全体でコマンドとして検査する。引用を含む代入先（`$h['k']+=1`）は引用外の最初の`=`系演算子で代入先と右辺に分け、代入先の引用内をデータ、右辺と添字内の括弧を検査対象とする。判定規則と範囲外は[フックのPOSIX・PowerShell字句解析](../agents/hook-posix-lexing.md#引用区間と代入演算子の判定)に集約する。コマンド位置の`.`はdot-sourcingとして拒否するが、直前のコマンドへ引数として渡す単独の`.`（`rg x .`）は、文境界・キーワード直後・動的な語の後を除いて通す。SSHの存在や接続先による素通し例外は設けない。検出を保証しない範囲は[検出保証の範囲外](../integration.md#検出保証の範囲外)にまとめる。実プロセス検証は[検証手順](../verification.md#通常e2eの検証範囲)を参照する。
