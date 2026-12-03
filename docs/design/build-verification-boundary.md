# 製品と検証の境界

`Publish-Prunlet.ps1`は入力とCargo設定のビルド前後の一致を検査し、`build-manifest.json`に入力の指紋、toolchain、target、製品のSHA-256を記録する。検証ビルドでは同じ入力からCoreのlibtestプローブを生成し、別crateの`tools/prunlet-fixtures`と`tools/prunlet-support`がfixture DLLと補助CLIを供給する。これらのhashもmanifestに記録し、候補を検証時に照合する。障害注入はテスト用のCoreに限定し、製品exe・配布ZIPには検証入口やツールを含めない。Core境界の結果は製品CLI・MCP・hookの実プロセス検証と区別する。

Apple Siliconの配布ZIPは、実機で`Publish-PrunletMac.sh`が対象コミットからビルドし、Developer ID署名と公証を経て、`scripts/Send-PrunletMacPackage.ps1`がR2の不変キーへ新規作成のみで送る。`prunlet-mac-release.yml`（タグ`v<版>`のrefでの`workflow_dispatch`）はビルドせず、R2の実物をHEADの版・commitと照合してから署名付きマニフェストを発行する。Appleの署名・公証の検証はクライアント側の責任である。macOSの削除境界の競合注入（`prunlet_macos_race_tests`）と更新用のR2応答置換・テスト鍵の受理は専用デバッグビルドに分離し、配布用には含めない。配布先と生成経路は[配布手順](../distribution.md)を参照する。

ビルドと検証の必須コマンドは[Windowsのビルド・検証](../agents/windows-build-verification.md)・[macOS・Linuxのビルド・検証](../agents/macos-linux-verification.md)、検証範囲とfixtureの保持・清掃は[検証手順](../verification.md)を参照する。
