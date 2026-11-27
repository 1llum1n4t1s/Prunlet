# Windowsのビルドと検証

Windows・Rustup/Cargo・MSVCビルドツール・Windows SDK・PowerShell 7を使う。ビルドは`scripts/Publish-Prunlet.ps1`に外部の絶対出力先を渡し、Cargoの出力・TEMP/TMPをリポジトリへ置かない。

```powershell
$buildRoot = Join-Path '<外部の作業ディレクトリ>' ('build-' + [guid]::NewGuid().ToString('N'))
pwsh -NoProfile -File .\scripts\Publish-Prunlet.ps1 -OutputDirectory $buildRoot
```

製品exeは`$buildRoot\publish`へ出力する。既定は`win-x64`（`x86_64-pc-windows-msvc`）、ARM64向けは`-Runtime win-arm64`（`aarch64-pc-windows-msvc`）を指定する。Cargo target・metadata・TEMP/TMP・fixture・reportはリポジトリ外の絶対パスへ隔離し、reportの親を事前作成する。ゴミ箱往復のfixtureは、ごみ箱が有効（即時削除設定でない）ボリュームに`-FixtureRoot`で置く。

検証時は`-IncludeVerificationProbe`で`publish/prunlet-verification.exe`・`publish/prunlet_fixtures.dll`・`publish/prunlet-support.exe`を同時に生成し、`build-manifest.json`で製品と検証用出力を照合する。Coreプローブを使う検証には`-RustProbePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`を一組で渡す。検証用出力は製品ZIPに含めない。

実装後は[検証手順](../verification.md)の記録なしファイルE2Eと、影響に応じたレジストリ・旧データ移行・導入検証を行う。CLI・stdio MCP・hookの実プロセスの終了コード・passed/failed・外部JSONで判定し、skip・CaseFilterだけの成功や未実行を全件合格にしない。

- 削除機能（ファイル・フック・移行・並行・待機キュー・レジストリ）のスクリプトと確認点: [windows-core-verification-scripts.md](windows-core-verification-scripts.md)
- 導入・起動時更新・配信のスクリプトと確認点: [windows-install-update-verification.md](windows-install-update-verification.md)

ゴミ箱全体の空化・既存項目の清掃は行わず、今回fixtureだけを扱う。検証後の清掃は[検証手順](../verification.md#検証後の保持と清掃)に従う。
