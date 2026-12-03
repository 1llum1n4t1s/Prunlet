# フックのPowerShell解析（常駐pwsh）

PowerShell本文の判定。実装は`src/rust/protocol/hook/powershell/`（`analyzer.ps1`・`client.rs`・`mod.rs`・`admin.rs`・`guard.rs`・`peer.rs`）。

## 役割の分担

- `analyzer.ps1`は常駐pwshで公式Parserを使い、実行されうるコマンド・メソッド呼び出し・`$PSDefaultParameterValues`の事象を1行JSONで返す。判定は持たない。変数を書き換えうる構文（`Set-Variable`・`[ref]`、共通パラメーター`-OutVariable`など）があれば、その変数（名前が不明なら全部）の定数伝播を諦める。
- 判定はRust（`mod.rs`）が[共通の判定表](hook-posix-parsing.md#判定表commandrs)で行う。
- 出力の形は規約版（`v1`）を持ち、スクリプトと版がパイプ名のhashに入る。どちらかを変えたら版を上げる。

## 常駐（client.rs・peer.rs）

- ユーザー限定のパイプ`prunlet-psast-<SID>-<hash>`へ1行送って1行受ける。常駐がなければCREATE_NO_WINDOWだけで切り離して起動し、標準入出力は継承しない（フックのstdoutが閉じなくなるため）。作業フォルダーは固定（Windowsはシステムフォルダー、Unixは`/`）。
- 接続ごとにサーバーのユーザーSID（Unixは相手のuid）が自分と一致するか確かめ、違えば`S11`。同じユーザーの偽サーバーは防げないが、`pwsh -File`は元々検査しないため新たな抜け道ではない（本人の判断）。
- Unixでは、idle終了で残ったソケット（`ECONNREFUSED`）を未起動として扱い、再起動する（新しいpwshの.NETが古いソケットを消してからbindする）。
- 10分無要求で自己終了。1要求8秒（接続6・応答3）、入口の安全網9秒（POSIX解析と共通、Codexのフックの期限10秒より短くする）。pwshを起動できないときは接続を待たず即座に拒否する。pwshなし・期限切れ・不正応答は`S11`で、PowerShell解析が要る入力だけを拒否する。

## 規則表

| ID | 規則 |
|---|---|
| S1 | 構文エラー、予約文字（U+E000） |
| S2 | 削除語（別名を含む）、`Remove-WmiObject`・`Remove-CimInstance`・`Clear-Item` |
| S3・S4 | `iex`（拒否文は`P7`）、動的なコマンド名（`P6`） |
| S5 | 危険なメソッド（`Delete*`・`InvokeScript`・`AddScript`・`AddCommand`・`NewScriptBlock`・`GetMethod(s)`・`InvokeMember`など）。`ForEach-Object -MemberName`・`.ForEach()`・`Invoke-CimMethod -MethodName`など名前を文字列で渡す経路も同じ検査。`${alias:x}=`・`${function:x}=`も拒否 |
| S7 | 固定形でない`-Verb`付き`Start-Process`（[許可リスト](#許可リストによる昇格)の登録先だけ例外） |
| E1 | 本人がHKLMに登録した実行ファイルだけの昇格起動。S7の拒否だけを外す（[許可リスト](#許可リストによる昇格)）。入れ子のpwshは`-NoProfile`付きのときだけ |
| S8 | `$PSDefaultParameterValues`の設定 |
| S9 | 動的部分が二重引用の中だけなら、最後の`/`・`\`より後ろを実行名として判定 |
| S11 | 解析器が使えない |
| W4 | 動的な値が単引用の定数の中だけなら許可 |

## 別名・関数の書き換え（G1、`guard.rs`）

本人決定（a）により静的な形だけを拒否する。行idは`rules.json`の`alias_path_*`。

- `Set-Alias`・`New-Alias`・`Import-Alias`（`sal`・`nal`・`ipal`、モジュール修飾を含む）は無条件で拒否。
- `alias:`・`function:`のパスを、読み取り系（`DRIVE_READERS`）以外のコマンドが静的な引数に取れば拒否。
- `New-Item`・`Set-Item`は、動的な語と削除語・`iex`の静的な語が併存すれば拒否（誤拒否を許容）。`New-PSDrive`は静的な`-PSProvider`がAlias・Function なら拒否。
- コロン形（`-Path:alias:\q`）は「パラメーター語＋値」の2語として読む。
- 既知の限界: 動的な値・パス・パイプ・splat、コロン形の配列、移動を経由した相対パス、`Set-Content`経由、`Rename-Item`・`Copy-Item`・`Move-Item`の動的な引数。この経路に個別の修正を重ねない。

## 管理者起動の固定形

`Start-Process`は、起動先が静的な`cmd`、`-ArgumentList`が単引用の1文字列で、配置済みCLIと同じ`--config`を含む形だけを許可する。読むのは既知の名前付き引数だけで、位置引数・省略形・重複は固定形としない。全文は[連携手順](../integration.md#sandboxとゴミ箱へのアクセス)。

## 許可リストによる昇格

S7の例外。本人が管理者のPowerShellで`HKLM\SOFTWARE\Prunlet\Hook`の値`ElevatedExecutables`（REG_MULTI_SZ、1行1絶対パス）へ登録した実行ファイルだけを、固定形以外でも`-Verb RunAs`で起動できる。Claudeが書けない場所であることが要件なので、`config.json`には置かず、書き込み用のCLIも作らない。読めない・不正な値は空（拒否側）。登録手順・パスの字句規則・無効にする名前・許可形・残るリスクは[連携手順](../integration.md#hookの検査範囲)に置き、ここへ複製しない。

- 照合は正規化なしの字句検査と、ASCII大小無視の完全一致。字句規則に外れる登録行と、任意ドライブの`Windows`配下・`--cli-executable`と同じパス・`prunlet`で始まる名前・インタープリター・シェル・LOLBinの登録行は無効として読み飛ばす。
- 許可形は`Start-Process`・`saps`・`start`の静的な`-FilePath`（または位置引数1つ）と`-Verb RunAs`、任意の`-Wait`・`-PassThru`・`-WindowStyle`・`-WorkingDirectory`だけ。それ以外の引数・重複は固定形にも許可形にもしない。
- 一致しても外すのはS7だけで、他の検査（S2・S5・G1など）は続ける。BashとCMDからのpwshのネストも同じ判定を通るが、`-NoProfile`が無い入れ子ではE1の許可リストを空にする（`Ctx.noprofile`→`PsRequest.elevation`）。
- 行群は`rules.json`の`elev_allow_*`・`elev_deny_*`（[規則表](hook-rules-table.md)）。

## 入口

`PowerShell`ツール（T8）と、shellが`pwsh`・`powershell`・Windowsで未指定の`exec_command`をPowerShellで読む。`settings.json`の`PreToolUse`のmatcherは`Bash|PowerShell`にする。
