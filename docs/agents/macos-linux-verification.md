# Apple Silicon・Linuxのビルドと検証

## Apple Silicon

Apple Silicon実機で`aarch64-apple-darwin`をビルドし、`CARGO_TARGET_DIR`と`TMPDIR`をリポジトリ外に置く。通常ビルドの`prunlet`で`Verify-MacRecordlessFiles.py`を実行し、パス境界は隔離した`PRUNLET_MACOS_UNIT_TEST_ROOT`で`cargo test --locked --lib -- --test-threads=1`を実行する。競合・起動時更新の変更では、影響に応じて`Verify-MacRaceBoundaries.py`・`Verify-MacStartupUpdate.ts`を実行する（待機キューとMach IPCは廃止し、`Verify-MacQueueIpc.py`も撤去した）。障害注入とR2応答の置換・テスト鍵の受理は`prunlet_macos_race_tests`を指定したデバッグビルドに限定する（Windowsは`prunlet_windows_update_tests`、Linuxは`prunlet_linux_update_tests`）。引数、署名済み更新候補、判定範囲は[Apple Siliconの検証](../verification.md#apple-siliconの検証)を参照する。

公開用ビルドは`bash scripts/Publish-PrunletMac.sh <外部の新規出力先> <40桁SHA>`をクリーンな対象コミットで実行する。

## Linux

x64・ARM64ともにGitHub ActionsのGitHub提供ランナー（x64は`ubuntu-24.04`、ARM64は`ubuntu-24.04-arm`）でビルドする。各CPUの通常配布実行体で`bun scripts/Verify-LinuxFiles.ts <実行体> <新規の外部出力先>`を実行する。ARM64環境でx64を検証する場合のQEMU・動的ローダーの引数と、隔離した`XDG_DATA_HOME`での検証範囲は[Linuxの検証](../verification.md#linuxの検証)に従う。

起動時更新の変更では、各CPUに対応するLinuxランナーで`bun scripts/Verify-UnixStartupUpdate.ts`を実行し、通常MCP起動で連続更新・延期・中断・拒否を確認する。R2応答の置換とテスト鍵の受理は`prunlet_linux_update_tests`を指定したデバッグビルドに限定し、候補は公開用と同じtar.gz形式を使う。
