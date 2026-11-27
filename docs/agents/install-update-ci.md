# 導入・自動更新・CI

Dependabotと依存検証のworkflowは[依存更新の境界](../../DESIGN.md#依存更新の境界)の検証条件と読取り権限を維持する。依存検証CIは追加E2E（`Verify-*.ps1`）の代替にならない。Windowsの`cargo test --locked`は`scripts/Invoke-PrunletTests.ps1`に集約し、`main`のpushとPRの`prunlet-tests.yml`（通常と`prunlet_windows_update_tests`付きの`--lib`）と、配信workflowの署名・R2配置より前のstepで動かす。Linuxの`cargo test --locked --lib`と`--test localization`は、同じ`prunlet-tests.yml`の`linux` job（`ubuntu-24.04`）でも`main`のpushとPRで動かし、タグを打つ前に確かめる（配信workflowと同じ範囲）。`prunlet-tests.yml`だけが`Swatinem/rust-cache`でtargetを保存し（保存は`main`のみ）、`-CargoTargetDirectory`でリポジトリ外の固定ディレクトリを渡す。配信workflowはキャッシュもこの引数も使わない。

Windowsのlatest導入の検証は`scripts/Install-Prunlet.ps1`の[導入契約](../../DESIGN.md#導入と検証の境界)に従い、開発クローンやローカルビルドで代用しない。インストーラーは署名付きマニフェストが指す最新版の署名済み更新ZIPだけを起動時更新と同じ条件で配置し、ソースをビルドしない。照合を緩めるスイッチ・環境変数やGitHubの資格情報の入口を追加せず、検証ではAuthenticode判定・HTTP取得・公開鍵定数のテスト鍵への置換を検証スクリプトとその写しの側に限る。更新タスク（`start-prunlet-mcp.ps1 -UpdateOnly`）は配布物の12ファイル構成を変えない。既存設定とACLの保持、再更新の冪等性、失敗時の原本保全も確認する。

WindowsのMCP起動時自動更新は手動導入とは別の経路である。[更新の設計](../../DESIGN.md#起動時自動更新)に従い、更新状態・製品排他・配布検証・容量検査を迂回しない。Windowsの配布物は`scripts/Package-PrunletUpdate.ps1`で生成し、`release/<版>`から生成・署名するrelease workflowとの形式の一致を維持する。署名は`scripts/Sign-PrunletBuild.ps1`（Sigilune）で行う。Windowsの公開ZIPは`scripts/Verify-ReleasePackage.ps1`へ`-RequireSignature`を含む引数を渡して生成元・署名と照合し、ZIP全体のSHA-256がR2への送信直前にも一致することを確認する。署名・ZIP生成・R2配置を変更した場合は、Sigiluneで実際に署名した外部の一時ビルドで検証する。
