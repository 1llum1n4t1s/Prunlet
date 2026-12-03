# フックの規則表と検証

[フックのshell解析境界](../design/hook-shell-parsing.md)の拒否・許可の正本は、`src/rust/protocol/hook/rules.json`（約1500行）の規則表とする。拒否例・通過例と、許容する誤拒否はこの表で決まり、文書に例を複製しない。

## 規則表の形

- 1行は`id`・`tool`（`Bash`・`exec_command`・`functions.exec_command`・`PowerShell`）・`shell`・`input`・`expect`（`allow`か`deny`）・`category`（拒否の区分）・`reason`を持ち、拒否で検知した語を固定するときだけ`token`を持つ。Windowsの読み方でしか成り立たない期待値の行だけ、任意の`os`（`"windows"`のみ。未知の値は`build.rs`が止める）を持つ。
- `build.rs`が1行ごとに名前付きの`#[test]`を生成し（`rules_tests.rs`が取り込む）、入口（`inspect_with`）へ要求を通して、許可・拒否と区分（と`token`）を照合する。規則IDは照合しないが、拒否文には含まれる。行を足せばテストが増え、表の外にテストを書かない。
- `reason`が「拒否のまま（親の決定）」などと書く行は、本人が決めた方針（G1、C5の不採用、W4、P6・S9、`env`連鎖の深さ上限、`Set-Alias`・`New-Alias`の拒否。`setsid`・`stdbuf`・`busybox`・`doas`・`watch`は名前の表ではなくラッパーの再帰と本文の再検査で拒否し、行は`r1fix_u3_*`。`su`・`runuser`・`sg`・`script`・`flock`の本文は表に載せた保守的な検査で、行は`dc_*`。S7の例外である管理者起動の許可リスト（`HKLM\SOFTWARE\Prunlet\Hook`の`ElevatedExecutables`）は、許可の行`elev_allow_*`と拒否の行`elev_deny_*`）を残したもの。許可リストの仕様は[PowerShell解析](hook-powershell-analyzer.md#許可リストによる昇格)。表と実装が食い違ったら、勝手に直さず決定を確かめる。
- shellの名前と系統の対応（`pwsh`・`powershell`・`cmd`・`bash`・`sh`・`zsh`、未指定、未知の名前）の行は、実行OSで結果が変わる（未指定はWindowsでPowerShell・他でPOSIX、未知の名前はWindowsでCMD・他でPOSIX）。Windowsでしか成り立たない期待値の行（未指定・未知の名前をPowerShell・CMDで読む前提）には`os:"windows"`を付け、生成テストもWindowsでだけ生成する（`#[ignore]`にはしない）。他の行は全OSで実行OSの判定と照合する。
- 拒否から許可へ変えた行（`cmp_*`など旧版との比較行）の妥当性は、表の変更ごとに別に審査する。

## 実プロセスの検証

- `scripts/Verify-HookParsing.ps1`は、入口の契約（対象外ツールは`{}`・検査できない入力は拒否・終了コード0・stdoutはJSON1行・`reasonValid`・fixture不変更）を実プロセスで確かめ、さらに`rules.json`の全行（ケース名`hook-rules/<id>`）を、固定のfixtureパスを検証対象のexeと設定へ置き換えて実プロセスのhookへ通す。単体テストの代替ではなく、配置済みのexeが同じ判定をすることの確認。
- `examples/hook_corpus.rs`は、履歴コーパスとの照合に使う開発用の入口（配布物の外）。製品の経路は通らず、同じ判定を塩つきの常駐pwshで行って拒否の内訳（区分・規則ID・語・解釈）を返す。
- `Verify-HookParsing.ps1`は、フックの実プロセスのPATHの先頭へ、出力先の下に作る空の`bash.exe`・`sh.exe`・`zsh.exe`のフォルダーを自分で足す（手でPATHを足さない）。Windowsの`shell=bash|sh|zsh`が「PATHに実行ファイルがあればPOSIX、無ければCMD」になるためで、本物のbashがあるCIの`windows-latest`でも同じ結果になる。見つからない側は`emptyPath`のケース（`shell-*-not-found-cmd`）でPATHを空にして確かめる。単体テスト（`cargo test`）の生成テストは、探索を常に「見つかった」として扱う。
- 規則・解析を変えたら、`cargo test --locked --lib`（生成テスト）と`Verify-HookParsing.ps1`の両方を通す。pwshがない環境では、PowerShellの解析が要る行は`S11`で拒否になるため、結果を合格に数えない。
