## Linuxの起動時自動更新

管理済み配置のCLI・MCP・hookは配置ルートの`.prunlet-linux-update.lock`を共有する。公式実行ファイルを配置ルートの`config.json`でMCP起動したときにだけ、排他取得を試みる。別プロセスが配置を使用中なら更新を延期する。排他取得後も配置と実行ファイルの実体を照合する。

同じCPU向けのtar.gzは展開先のパスを作らずに解析し、`prunlet`・`manifest.json`の2項目、各上限、実行体の長さ・SHA-256・ELFのCPUを照合する。同じ`bin`に新しいinodeを作成し、同期した候補から版・コミット・CPUを読み返す。配置と新旧の実体を再照合して実行ファイルの名前を原子的に置き換える。共用ロックの取得後に世代が変わっていた入口は現行の実行体を起動する。取得・候補検証に失敗した場合は標準エラーへ理由を出し、現行のMCPを起動する。置換対象を実行ファイルだけに絞り、設定・復元領域・Codex登録を保持する。

Linux版の配布tar.gzは、`v<版>`タグのpushで動く`.github/workflows/prunlet-linux-release.yml`が、x64は`ubuntu-24.04`、ARM64は`ubuntu-24.04-arm`のGitHub提供ランナーでビルドする。Rustテスト、`Verify-LinuxFiles.ts`・`Verify-UnixStartupUpdate.ts`、`manifest.json`（版・commit・runtime・長さ・SHA-256）の照合、実行体のglibc要件が2.39以下であることの確認を通した成果物だけを、Secretsを持たないbuild jobからEnvironment `release`のpublish jobへ渡し、`scripts/Publish-PrunletLinuxR2.ps1`が中身を再検査してR2へ置き、署名付きマニフェストを発行する。手動取得用の固定名（`download/latest/`のtar.gzと`.sha256`）は最新ポインタの後に置き換える。`ubuntu-latest`はglibc要件が2.39を超える版へ移ったため使わず、ランナーを固定する。配信しない検証は、タグ以外のrefでの`workflow_dispatch`で行う。
