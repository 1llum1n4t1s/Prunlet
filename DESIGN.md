# Prunletの設計

Prunletは、AIエージェントに許可されたファイル・フォルダー削除をCLIとMCPへ集約し、共通の検証経路で処理する。通常のファイル削除はOSのゴミ箱へ委ね、復元用記録を残さない。Windowsは条件限定の永久削除と、トランザクションによるレジストリ削除・復元も扱う。利用手順は[README](README.md)、連携は[Windows](docs/integration.md)・[macOS](docs/macos.md)・[Linux](docs/linux.md)、検証は[検証手順](docs/verification.md)を参照する。詳細は`docs/design/`の各文書に置く。

- [構成と責務](docs/design/architecture.md): Rust実装のCLI・MCP・hook・保守入口とOS別層の責務。
- [保存領域と保護](docs/design/storage-protection.md): `backupDirectory`のmetadata基点と旧領域の保護。
- [復元データの自動整理](docs/design/recovery-cleanup.md): レジストリ復元データの保持（7日・1 GiB）と整理。
- [不変条件と設計判断](docs/design/invariants.md): 別経路への付け替え禁止や非自動再送など。
- [製品と検証の境界](docs/design/build-verification-boundary.md): ビルド・配布ZIP・検証の境界。

## フックのshell解析境界

入口T1〜T8（系統は1つだけ。Bashツールはbash・sh・zshと同じPOSIX、pwsh・powershellとPowerShellツールはPowerShell、cmdはCMD、shell未指定はWindowsでPowerShell・他でPOSIX、未知の名前はWindowsでCMD・他でPOSIX）、POSIXの型付きAST（`brush-parser`）・PowerShellの常駐pwsh Parser・CMDの許可制による3系統の検査、規則表`rules.json`、検査不能時の拒否、prunletの信頼パス。[詳細](docs/design/hook-shell-parsing.md)

## 削除と復元のデータフロー

Windowsの検証・ゴミ箱移動・限定的な永久削除、結果DTO、件数上限、並列・診断。判断は`files::decide`の純粋関数（観測→判断→実行）に集約し、テストの障害注入は`Probe`で行う。永久削除の木は2パス（パス1で相対openにより前順に捕捉・保持、パス2で後順に空確認と固定handle削除）で消す。失敗の診断はRestart Managerだけに絞る。独自のゴミ箱（退避フォルダー）は作らない。[詳細](docs/design/file-deletion-dataflow.md)

## 廃止した待機キュー

使用中の対象を待つ明示ジョブ（CLIの`delete-queue`系・MCPの`action`・`jobId`・macOSのMach IPC常駐worker）とハードリンク保護は廃止した。使用中の対象は待たず、通常の削除が結果を返す。[詳細](docs/design/delete-wait-queue.md)

## macOSのファイル削除

FD固定とTrash照合による同期削除。[詳細](docs/design/macos-file-deletion.md)

## Linuxのファイル削除

ホームTrashへの`renameat2`移動と`.trashinfo`、マウント照合。[詳細](docs/design/linux-file-deletion.md)

## レジストリの削除と復元

snapshot・完全security bytes・トランザクションによる削除と非上書き復元。[詳細](docs/design/registry-delete-restore.md)

## 旧ファイル復元データの明示移行

`migrate`による所有確認済みの旧データのゴミ箱破棄。[詳細](docs/design/legacy-file-migration.md)

### 更新・導入後の一時物の自動整理

`maintain`時に自アプリの一時物だけを完全一致で整理する。[詳細](docs/design/housekeeping.md)

## ローカライズ

人が読む文言だけを9言語で切り替える。[詳細](docs/design/localization.md)

## 導入と検証の境界

署名済み更新ZIPだけを配置する導入の境界。[詳細](docs/design/install-boundary.md)

### 起動時自動更新

R2の署名付きマニフェストによるWindowsの更新。[詳細](docs/design/startup-update.md)

### macOSの起動時自動更新

署名・公証済み単一実行ファイルの更新。[詳細](docs/design/macos-startup-update.md)

### Linuxの起動時自動更新

tar.gzと固定ロックによる更新。[詳細](docs/design/linux-startup-update.md)

### Windows Setup（Velopack）版の更新

Velopack管理下のSetup版の取得・信頼検査・適用。[詳細](docs/design/velopack-update.md)

## 依存更新の境界

Dependabotと依存検証の条件。[詳細](docs/design/dependency-updates.md)
