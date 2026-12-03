# フックのPowerShell解析（常駐pwsh）

[フックのshell解析境界](../design/hook-shell-parsing.md)から分けた、PowerShell本文の判定。実装は`src/rust/protocol/hook/powershell/`（`analyzer.ps1`・`client.rs`・`mod.rs`・`admin.rs`・`guard.rs`・`peer.rs`）。自前の字句解析と、非strict・strictの2系統は廃止した。

## 役割の分担

- `analyzer.ps1`は常駐するpwshで、公式のParserでASTを取り、実行されうるコマンド・メソッド呼び出し・`$PSDefaultParameterValues`の事象を1行JSONで返す。返すのは静的な値・動的な部分・入れ子・定数伝播という事実だけで、規則の判定は持たない。変数を書き換えうる構文（`Set-Variable`・`[ref]`など）が1つでもあれば、定数伝播をすべて諦める。
- 判定はRust側（`mod.rs`）にあり、事象を共通の判定表（[POSIX解析と判定表](hook-posix-parsing.md#判定表commandrs)）へ渡す。削除語・動的な名前・ラッパーの再検査は系統によらず同じ規則になる。
- 解析器の出力の形は規約版（`v1`）を持ち、スクリプト本文と規約版がパイプ名のhashに入る。出力の形かスクリプトを変えたら版を上げ、旧常駐と混ざらないようにする。

## 常駐の起動と期限（client.rs）

- 要求ごとにユーザー限定の名前付きパイプ`prunlet-psast-<SID>-<hash>`（CurrentUserOnly）へ接続し、1行を送って1行を受ける。常駐がなければ`pwsh`を切り離して起動し、パイプが現れるまで再試行する。起動フラグはCREATE_NO_WINDOWだけで、標準入出力は継承しない（継承するとフックのstdoutのパイプが常駐に残り、呼び出し側がEOFを待ち続けるため）。
- 接続のたびに、サーバー側の本人確認をする（`peer.rs`）。パイプ名は予測できるため、先に同名のパイプ・ソケットを作った別ユーザーのプロセスが「問題なし」を返せないようにする。Windowsは`GetNamedPipeServerProcessId`でサーバーのPIDを得て、`OpenProcess`（`PROCESS_QUERY_LIMITED_INFORMATION`）・トークンのユーザーSIDが自分と一致することを確かめる。Unixはソケットの相手のuid（Linuxは`SO_PEERCRED`、macOSは`getpeereid`）が自分と一致することを確かめる。確認できなければ偽サーバーとして接続を失敗にし、解析不能（`S11`）の拒否になる。
  - 既知の限界: 同じユーザーのプロセスが立てた偽サーバーは防げない。本物の常駐が自己終了した後に同名のパイプを作り、問題なしを返し続ければ、PowerShellとして解析する削除が通る。ただし偽サーバーを起動する`pwsh -File <ps1>`はもともと中身を検査せずに許可されており、そのスクリプトから直接削除もできるため、新たな抜け道にはならないとして塞がない（本人の判断）。
- 常駐の作業フォルダーは固定の場所（Windowsはシステムフォルダー、Unixは`/`）で起動する。フック起動時の作業フォルダーを最大10分握って、削除・改名を妨げないため。
- 最後の要求から10分で常駐は自己終了する。1要求の上限は5秒（接続3秒・応答2秒）、フック入口の安全網は6秒。冷起動は約1.5〜1.7秒、温かい常駐は約24ms（debugビルド）。
- pwshがない・期限切れ・不正な応答は解析不能（`S11`）として、PowerShellの解析が要る入力だけを拒否する。POSIXとCMDの判定はpwshなしで動く。

## 規則表

| ID | 規則 |
|---|---|
| S1 | 構文エラー、予約文字（U+E000）を含む入力を拒否。構文エラーはどの系統でも拒否 |
| S2 | 削除語（別名`ri`・`rm`・`del`・`rmdir`を含む）を拒否 |
| S3 | `Invoke-Expression`・`iex`を拒否（拒否文のIDは`P7`） |
| S4 | 動的なコマンド名を拒否（拒否文のIDは`P6`） |
| S5 | 危険なメソッド（`Delete*`・`InvokeScript`・`AddScript`・`InvokeCommand`・`NewScriptBlock`・`GetMethod(s)`・`InvokeMember`・`InvokeVerb`）の呼び出しを拒否 |
| S5（名前を値に取る経路） | メソッド名を文字列で渡す経路の値も、同じ検査（`Delete*`など）へ通す。`%`・`ForEach-Object`の位置引数と`-MemberName`（省略形・`-名前:値`を含む）、`.ForEach()`・`.Where()`の文字列引数、`Invoke-CimMethod`・`Invoke-WmiMethod`の`-MethodName`・`-Name`が対象。動的な名前、`ForEach-Object`・`.ForEach()`のワイルドカードの名前は拒否する。`AddCommand`・`AddStatement`・`AddArgument`・`AddParameter(s)`・`CreatePipeline`・`CreateNestedPipeline`も危険なメソッドに含める |
| S2（`guard.rs`） | `Remove-WmiObject`・`Remove-CimInstance`・`Clear-Item`（別名`rwmi`・`rcim`・`ci`を含む。`Clear-Item`はレジストリ値の削除になる）を削除コマンドとして拒否する |
| G1（`guard.rs`） | `Set-Alias`・`New-Alias`・`sal`・`nal`（モジュール名付き`Microsoft.PowerShell.Utility\Set-Alias`を含む）と`Import-Alias`（`ipal`）は、値にかかわらず無条件で拒否する（値は`iex`・`Get-Command Remove-I*`など静的に決められず、後で削除や本文の実行を呼べるため）。`alias:`・`function:`のパス（`alias:\q`・`Alias::q`・`function:\q`を含む）を、読み取り系（`Get-ChildItem`・`Get-Item`・`Get-Content`・`Test-Path`・`Get-Alias`・`Resolve-Path`とその別名）以外のコマンドが引数に取れば拒否する。書き込み系の名前の表は持たない。残る経路は静的な形だけを判定する（下の「別名・関数の書き換え経路」。動的な形は既知の限界）。`${alias:a}=`・`${function:a}=`の代入は`S5`の区分で拒否する |

### 別名・関数の書き換え経路（G1、静的な形だけを拒否する）

本人決定（a）により、`alias:`・`function:`への書き込みだと静的に分かる形と、`Set-Alias`・`New-Alias`・`Import-Alias`だけを拒否する。動的な形は検出せず、既知の限界として下に挙げる。行idは`rules.json`の`alias_path_*`（限界の行は期待値`allow`、reasonに「既知の限界（本人決定 (a)）」と書く）。

| 経路 | コマンド（別名を含む） | 拒否する形 |
|---|---|---|
| A1 | `Set-Alias`・`New-Alias`・`Import-Alias`（`sal`・`nal`・`ipal`） | 無条件 |
| A2 | 読み取り系（`DRIVE_READERS`）以外のすべてのコマンド（`check_value`） | `alias:`・`function:`のパス（`Microsoft.PowerShell.Core\Alias::`、`-Path:alias:\q`、静的な`Set-Location alias:`を含む）を静的な引数に取る形。`Set-Location alias:`の後の相対パスの書き込みは、この`Set-Location`自体が拒否される |
| A3 | `New-Item`・`Set-Item`（`ni`・`si`）。従来からの規則（`check_dynamic_path`） | パラメーター語でない語（名前付きパラメーターの値を含む）のどれかが動的で、ほかの静的な語（`-Value`・`-Name`・`-ItemType`の値など、Value以外も含む）のどれかが削除語・`iex`・`Invoke-Expression`の形（`check_dynamic_path`）。動的な語がない、または該当語のない形は許可 |
| （A3の誤拒否） | 同上 | 静的な語に削除語が混じる形は、値でなくても拒否する。例: `New-Item -ItemType Directory -Path $root -Name rd`（`rd`が削除語）は、`-Path $root`が動的な語になるため拒否される（誤拒否として許容する） |
| A4 | `New-PSDrive`（`ndr`・`mount`） | 名前付きの`-PSProvider`（`-PSProvider:Alias`のコロン形を含む）が静的にAlias・Function（修飾つきを含む） |
| A5 | `Clear-Item`・`Remove-Item` | 削除系として`S2`・共通の判定表が拒否 |
| A6 | `${alias:x}=`・`${function:x}=` | 解析器の事象を`S5`の区分で拒否 |

- コロンでつないだ形（`-Force:$true`・`-Path:alias:\q`）は、解析器が「パラメーター語（`raw`に`:`を含む）＋値」の2語で返すため、`bind`はスイッチ名でも次の語を値として読み、位置引数にずらさない。
- 既知の限界（検出しない。本人決定 (a)。以後この経路に個別の修正を重ねない）: 動的な値・パス・パイプ入力・splat・`-Target`、コロン形の引数に配列を渡す形（`New-Item -Path:Alias:,C:\work -Name q -Value pwsh`。`analyzer.ps1`がコロン形の配列を要素に分けず動的な語にする）、移動（`Set-Location -LiteralPath`・パイプ・`SetLocation`メソッド・動的なパスへの`cd`）を経由した相対パスの書き込み、`New-PSDrive`の位置引数と動的な・省略した`-PSProvider`、`Set-Content`・`Add-Content`を経由した別名・関数の書き換え。`Rename-Item`・`Copy-Item`・`Move-Item`の動的なPath・Destination・パイプ入力も検出しない。
- 読み取り（`Get-ChildItem Alias:`・`Get-Alias`など`DRIVE_READERS`）は従来どおり許可する。
| 共通パラメーター | `-OutVariable`・`-PipelineVariable`・`-ErrorVariable`・`-WarningVariable`・`-InformationVariable`（別名`-ov`・`-pv`・`-ev`・`-wv`・`-iv`と前方一致を含む）が書き換える変数は、代入と同じく定数伝播から外す（名前が文字列定数でなければ定数伝播をすべて諦める） |
| S7 | 固定形でない昇格（`-Verb`付き）の`Start-Process`を拒否 |
| S8 | `$PSDefaultParameterValues`の設定を拒否 |
| S9 | 動的な部分が二重引用の中だけで、最後の`/`・`\`より後ろが静的な名前は、その末尾を実行名として判定表へ渡す（P6と同じ扱い） |
| S11 | 解析器が使えない場合に拒否 |
| W4 | 動的な値が単引用の文字列定数の中にだけあるなら、定数として許可する。外にあれば拒否 |

拒否できない入れ子（`cmd /c`・`pwsh -c`・`sh -c`の本文）は判定表のラッパー規則で再検査する。深さは4段、括弧の入れ子は解析器へ送る前に数えて64段までとし、超えたら拒否する（`P9`）。

## 管理者起動の固定形

`Start-Process`は原則拒否し、共通指示の管理者CMD起動の固定形だけを許可する（`admin.rs`）。起動先は静的な`cmd`・`cmd.exe`・`C:\Windows\System32\cmd.exe`、`-ArgumentList`は単引用の1つの文字列で、配置済みCLI（`--cli-executable`）と同じ設定（`--config`）の完全一致（ASCII大文字小文字のみ無視）を含む形に限る。名前付き引数（`-FilePath`・`-ArgumentList`・`-Verb`・`-WindowStyle`・`-WorkingDirectory`・`-Wait`・`-PassThru`・`-NoNewWindow`）だけを読み、位置引数・省略形・`-名前:値`・重複・未知の名前は固定形としない。固定形以外の`-Verb`付き起動は`S7`で拒否し、起動制御だけの例外にとどめる（実削除は起動先のCLIが行う）。固定形の全文は[連携手順](../integration.md#sandboxとゴミ箱へのアクセス)に集約する。

## 入口

系統は入口で1つだけ決める。`exec_command`系はshellの名前で決め（表と照合規則は[入口の規則](../design/hook-shell-parsing.md)）、PowerShellになるのは`pwsh`・`powershell`と、Windowsでshellが未指定のときである。`PowerShell`ツール（T8）は常にPowerShellで読む。`PowerShell`ツールの入力は旧版では判定していなかった。本人の`settings.json`では、`PreToolUse`のmatcherを`Bash|PowerShell`にしてT8を呼ぶ。1.0.59以前のフックはPowerShellツールの入力を素通りさせるため、1.0.60を導入するまでは従来のラッパー（`~/.claude/hooks/powershell-guard.ts`、EncodedCommandへ写して検査）も併用する。
