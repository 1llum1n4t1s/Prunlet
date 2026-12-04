# フックのPowerShell解析（常駐pwsh）

PowerShell本文の判定。実装は`src/rust/protocol/hook/powershell/`（`analyzer.ps1`・`client.rs`・`mod.rs`・`admin.rs`・`guard.rs`・`peer.rs`）。

## 役割の分担

- `analyzer.ps1`は常駐pwshで公式Parserを使い、実行されうるコマンド・メソッド呼び出し・`$PSDefaultParameterValues`の事象を1行JSONで返す。判定は持たない。変数を書き換えうる構文（`Set-Variable`・`[ref]`、共通パラメーター`-OutVariable`など）があれば、その変数（名前が不明なら全部）の定数伝播を諦める。
- 判定はRust（`mod.rs`）が[共通の判定表](hook-posix-parsing.md#判定表commandrs)で行う。
- 出力の形は規約版（`v1`）を持ち、スクリプトと版がパイプ名のhashに入る。どちらかを変えたら版を上げる。

## 常駐（client.rs・peer.rs）

- ユーザー限定のパイプ`prunlet-psast-<SID>-<hash>`へ1行送って1行受ける。常駐がなければCREATE_NO_WINDOWだけで切り離して起動し、標準入出力は継承しない（フックのstdoutが閉じなくなるため）。作業フォルダーは固定（Windowsはシステムフォルダー、Unixは`/`）。
- 接続ごとにサーバーのユーザーSID（Unixはuid）を照合し、違えば`S11`。同じユーザーの偽サーバーは`pwsh -File`と同じく対象外（本人の判断）。
- Unixでは残ったソケット（`ECONNREFUSED`）を未起動として扱い、再起動する。
- 10分無要求で自己終了。1要求8秒（接続6・応答3）、入口の安全網9秒（Codexの期限10秒未満）。pwshなし・期限切れ・不正応答は`S11`で、PowerShell解析が要る入力だけを拒否する（起動できなければ即座に）。

## 規則表

| ID | 規則 |
|---|---|
| S1 | 構文エラー、予約文字（U+E000） |
| S2 | 削除語（別名を含む）、`Remove-WmiObject`・`Remove-CimInstance`・`Clear-Item` |
| S3・S4 | `iex`（拒否文は`P7`）、動的なコマンド名（`P6`） |
| S5 | 危険なメソッド（`Delete*`・`InvokeScript`・`AddScript`・`AddCommand`・`NewScriptBlock`・`GetMethod(s)`・`InvokeMember`など）。`ForEach-Object -MemberName`・`.ForEach()`・`Invoke-CimMethod -MethodName`など名前を文字列で渡す経路も同じ検査。`${alias:x}=`・`${function:x}=`も拒否 |
| S7 | 固定形でない`-Verb`付き`Start-Process` |
| E2 | [静的な絶対パスexeの昇格起動](#静的な絶対パスexeの昇格起動e2)だけS7を外す（旧E1の登録制は廃止） |
| S8 | `$PSDefaultParameterValues`の設定 |
| S9 | 動的部分が二重引用の中だけなら、最後の`/`・`\`より後ろを実行名として判定 |
| S11 | 解析器が使えない |
| W4 | 動的な値が単引用の定数の中だけなら許可 |

S1（PowerShell系統）とS7の拒否文には、判定と`Reason::message()`を変えずに、原因と許可される形・書き換え方の補足を足す（`mod.rs`の`rejection_text`・`inspection_limit_text`）。

## 別名・関数の書き換え（G1、`guard.rs`）

本人決定（a）により静的な形だけを拒否する。行idは`rules.json`の`alias_path_*`。

- `Set-Alias`・`New-Alias`・`Import-Alias`（`sal`・`nal`・`ipal`、モジュール修飾を含む）は無条件で拒否。
- `alias:`・`function:`のパスを読み取り系（`DRIVE_READERS`）以外が静的な引数に取れば拒否（コロン形`-Path:alias:\q`は2語として読む）。
- `New-Item`・`Set-Item`は動的な語と削除語・`iex`が併存すれば拒否。`New-PSDrive`は`-PSProvider`がAlias・Functionなら拒否。
- 動的な値・パイプ・splat・相対パス・`Set-Content`などは既知の限界で、個別の修正を重ねない。

## 管理者起動の固定形

`Start-Process`は、起動先が静的な`cmd`、`-ArgumentList`が単引用の1文字列で、配置済みCLIと同じ`--config`を含む形だけを許可する。読むのは既知の名前付き引数だけで、位置引数・省略形・重複は固定形としない。全文は[連携手順](../integration.md#sandboxとゴミ箱へのアクセス)。

## 静的な絶対パスexeの昇格起動（E2）

登録なしで、静的な絶対パスの`.exe`への`Start-Process -Verb RunAs`を確認なしで許可する（本人の決定。UAC無効の環境で昇格を気にしない）。旧E1のHKLM`ElevatedExecutables`の登録制は廃止し、既存の値は読まない（キーも消さない）。字句規則・無効にする名前・許可形・残るリスクは[連携手順](../integration.md#hookの検査範囲)が正本。

- 使えるのはWindowsの`PowerShell`ツールの本文だけ（`mod.rs`の`may_elevate`→`PsRequest.elevation`）。入れ子のpwsh・Bashツール・`exec_command`（Codexの形）・`turn_id`のある入力は使えず、S7で拒否する。
- 外すのはS7だけで、S2・S5・G1などは続ける。`-ArgumentList`・動的な値・変数の定数伝播での許可には広げない。
- 行群は`rules.json`の`elev_allow_*`・`elev_deny_*`。

## 入口

`PowerShell`ツール（T8）と、shellが`pwsh`・`powershell`・Windowsで未指定の`exec_command`をPowerShellで読む。`settings.json`の`PreToolUse`のmatcherは`Bash|PowerShell`にする。
