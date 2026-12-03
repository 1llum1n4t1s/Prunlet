# Prunletの開発

現在の構造と設計判断は[DESIGN.md](DESIGN.md)を参照する。削除処理は`src/rust`のファイル・レジストリ・移行Coreに集約し、CLI・MCP・フックで別の削除方式を実装しない。Rustの版は[`rust-toolchain.toml`](rust-toolchain.toml)、依存の解決は`Cargo.lock`に従う。

## 共通の規則

- 拒否された削除を別shell・別経路へ付け替えて再試行しない。`failed`と`ambiguous`は非成功で、不明な削除は自動再送せず、元対象とゴミ箱（Trash）を確認する。
- 配信・更新の署名・SHA-256・版などの照合を緩めるスイッチ・環境変数・既定値を追加しない。未検証・skip・未実行を合格に数えない。
- Cargo target・TEMP/TMP・fixture・reportはリポジトリ外の絶対パスへ置く。検証は実プロセスの終了コード・外部JSONで判定する。
- コードコメントは日本語。[README](README.md)は利用者向け、[DESIGN.md](DESIGN.md)は現在の設計、連携と検証の詳細は`docs/`、作業規約は本ファイルと`docs/agents/`に置き、同じ説明を複製せず参照する。

## 変更前に読む文書

- Windowsのファイル・フォルダー削除、sandbox・管理者起動を変更する前に[windows-file-deletion.md](docs/agents/windows-file-deletion.md)を読む。
- レジストリ削除・保護アクセス・保持制御を変更する前に[registry-deletion.md](docs/agents/registry-deletion.md)を読む。
- 並列削除を変更する前に[delete-concurrency.md](docs/agents/delete-concurrency.md)を読む（待機キューは廃止済み）。
- 旧ファイルデータの`migrate`を変更する前に[legacy-file-migration.md](docs/agents/legacy-file-migration.md)を読む。
- macOS・Linuxの削除実装を変更する前に[macos-linux-implementation.md](docs/agents/macos-linux-implementation.md)を読む。
- Windowsのビルド・検証スクリプトを実行・変更する前に[windows-build-verification.md](docs/agents/windows-build-verification.md)を読む。
- macOS・Linuxのビルド・検証を実行・変更する前に[macos-linux-verification.md](docs/agents/macos-linux-verification.md)を読む。
- 署名・R2配信・リリース・Velopack・X告知を変更する前に[release-distribution.md](docs/agents/release-distribution.md)を読む。
- インストーラー・起動時自動更新・CI・依存更新を変更する前に[install-update-ci.md](docs/agents/install-update-ci.md)を読む。
- 削除要求の件数上限を変更する前に[delete-input-limits.md](docs/agents/delete-input-limits.md)を読む。
- Windowsの固定handleによる削除・失敗診断を変更する前に[windows-fixed-deletion.md](docs/agents/windows-fixed-deletion.md)を読む。
- フックのPOSIX解析（`brush-parser`のAST・判定表・ラッパー・ssh）を変更する前に[hook-posix-parsing.md](docs/agents/hook-posix-parsing.md)、PowerShell解析（常駐pwsh・Parser）を変更する前に[hook-powershell-analyzer.md](docs/agents/hook-powershell-analyzer.md)を読む。
- フックのCMD規則（許可制の`cmd.rs`）を変更する前に[hook-cmd-rules.md](docs/agents/hook-cmd-rules.md)、規則表`rules.json`・生成テスト・`Verify-HookParsing.ps1`を変更する前に[hook-rules-table.md](docs/agents/hook-rules-table.md)を読む。規則IDはその表・実装コメント・テストで揃える。
- フックの計時の記録（`.prunlet-hook-timing.*.jsonl`・入口からの期限）を変更する前に[hook-timing-log.md](docs/agents/hook-timing-log.md)を読む。
- レジストリのリンク・Classes aliasの判定を変更する前に[registry-link-alias-guard.md](docs/agents/registry-link-alias-guard.md)、記録の公開・整理を変更する前に[registry-snapshot-publication.md](docs/agents/registry-snapshot-publication.md)を読む。
- 起動時更新のstage・cacheを変更する前に[startup-update-cache.md](docs/agents/startup-update-cache.md)、更新タスクと導入mutexを変更する前に[update-task-install-mutex.md](docs/agents/update-task-install-mutex.md)を読む。
- 削除機能の検証スクリプトは[windows-core-verification-scripts.md](docs/agents/windows-core-verification-scripts.md)、導入・更新・配信の検証は[windows-install-update-verification.md](docs/agents/windows-install-update-verification.md)に従う。
- 人が読む文言・READMEを変更する前に[localization-readme.md](docs/agents/localization-readme.md)を読む。
