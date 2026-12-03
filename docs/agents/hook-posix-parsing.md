# フックのPOSIX解析と判定表

POSIX本文の解析と、全系統が共有する判定表。入口と系統の決め方は[フックのshell解析境界](../design/hook-shell-parsing.md)。実装は`src/rust/protocol/hook/`の`posix/`・`command.rs`・`wrap.rs`・`ssh.rs`。

## POSIXの解析（posix/）

- `brush-parser`（`=0.5.0`固定、Dependabotは無視）の型付きASTを巡回する。読めない構文は`P1`で拒否し、自前の字句解析は持たない。
- `word.rs`は静的な語を値に、決まらない語を番兵（U+E000）入りのテンプレートにする。入力中の番兵は拒否する。`escape.rs`は`$'..'`・`printf`・`echo -e`の退避を復号し、復号できない形や`%s`・`%b`・`%%`以外の変換は動的として扱う。
- 変数は定数伝播で追う（`X=rm; $X a`は拒否）。分岐・ループ・サブシェル・パイプライン内の代入と再代入は決められないとし、動的な実行名は`P6`。
- `brace.rs`はコンマ形のブレース展開を展開後の語で判定し、64語超は`P5`。
- `stdin.rs`はシェル（`sh`・`ssh`・`cmd`・`pwsh`）へ流れる標準入力を見積もり、静的なら再検査、決まらなければ`H1`。データだけのヒアドキュメントは拒否しない。
- `nested.rs`は`trap`・`alias`・git の`alias.*`（`!`始まり）と`core.pager`・`find -exec`系の本文を再検査し、動的なら`P4`。

## 本文を実行するコマンドの表と`-c`

- 名前でシェルと分かる語（`SHELLS`、`sh`で終わる名前、`pwsh`・`cmd`）は引数のどの位置でも、その後ろを各系統で主に検査する。出力だけのコマンド（`echo`・`printf`・`Write-Output`・`Write-Host`）はG1だけ。
- `su`・`runuser`・`sg`・`script`・`flock`は位置を読まず保守的に検査する。動的な引数は`P4`、静的な全引数（`-lc'…'`・`--x=…`の後ろの部分を含む）を本文として、全位置から後ろをコマンドとして検査する。例外は`runuser -u 利用者 --`の後ろだけ（直接実行のため動的引数を許す）。
- 未知のコマンドの`-c`はただのオプションで、静的な値の先頭の語だけを削除語と照合する（`P2`）。`wc -c "$f"`・`gcc -c`は通る。
- 既知の限界: 未知の`-c`の2語目以降の削除語と、インタープリターのコード（`python -c`・`node -e`）は見逃す（[検出保証の範囲外](../integration.md#検出保証の範囲外)）。

## 失敗は拒否側

判定は64 MiBスタックの別スレッド・`catch_unwind`・9秒の期限で行い、panic・期限切れは`P1`、入れ子は括弧64段・ラッパー4段を超えたら`P9`。stdoutは常にJSON1行・終了コード0。

## 判定表（command.rs）

3系統がコマンド名と評価済みの引数を渡す。削除語の表は1つ。

| ID | 規則 |
|---|---|
| P2 | 実行名（パス・拡張子を除く）が削除コマンド名（`rm`・`rmdir`・`del`・`erase`・`rd`・`unlink`・`shred`・`rimraf`・`srm`・`Remove-Item`・`ri`・`Remove-ItemProperty`・`rp`・`Clear-RecycleBin`） |
| P3 | `env -S`の本文が動的 |
| P4 | `sh -c`・`pwsh -Command`・`-EncodedCommand`・上記本文実行コマンドの本文が動的 |
| P6・P8 | 実行名が動的・グロブ |
| P7 | `iex`、動的な`eval`・`source`・`.` |
| P10 | `xargs`・`find -exec`の先が削除コマンド、`find -delete` |
| R1 | `reg delete`、操作が動的な`reg` |
| G1 | 未知のコマンドの静的な引数が削除コマンド名と一致（検索系の位置パターンは除く） |
| H1・H2 | 決まらないシェル入力、`ssh`先の削除語 |

- 前置コマンド（`sudo`・`env`・`timeout`・`nice`・`setsid`・`busybox`・`wsl`など）はオプションを読み飛ばして実コマンドを再検査する。`watch`・`parallel`・`sudo -s`は本文を再検査、`at`・`batch`は標準入力を本文とする。
- POSIXの`start`は実体`/usr/bin/start`が`$COMSPEC //c start 引数…`を実行するため、cmdの`start`文として読む。`start 全引数`をCMDの本文として[C2・C3](hook-cmd-rules.md)で検査し、動的な引数はC6で拒否する（`start-process`・`saps`とPowerShell・CMD系統の`start`は従来どおり）。標準入力が静的なら語を引数の末尾へ足して検査し、動的ならC6で拒否する。`xargs`は静的な標準入力の語を実行先の引数へ足して検査する（`echo 'd^el x' | xargs cmd //c`も拒否される）。
- `xargs`の入力は実際の分割を再現しきれないため、語・入力全体・行（`-I`の置換を含む）の複数の読みを作り、どれかが拒否なら拒否する。入力が動的、または`-a`・`--arg-file`のときは番兵入りの動的語を足し、本文を取る実行先（`sh -c`・`cmd`・`start`など）を拒否する（`grep`など本文を取らない実行先は許可のまま）。
- C8: `start`が実行する`$COMSPEC`を差し替えさせないため、POSIXで`COMSPEC`を`cmd`以外にする形を拒否する。詳細は[hook-cmd-rules.md](hook-cmd-rules.md)のC8。
- パスのない`prunlet`は信頼しない（信頼は`--cli-executable`と一致するパスだけ）。
- `ssh`先は系統を決められないため、引用・波括弧を外した形で削除語を字句検査する（`ri`・`rp`は除く）。素通しの例外はない。
