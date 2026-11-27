# Windowsの削除機能の検証スクリプト

ファイル・フック・移行・並行・レジストリなど削除機能の変更ごとに実行するスクリプトと確認点。共通の方針は[ビルドと検証](windows-build-verification.md)、手順の詳細は[検証手順](../verification.md)に従う。

- ファイル: `scripts/Verify-RecordlessFiles.ps1`へ今回のexe、プローブ・manifest・SHA-256、新しい外部出力・reportを渡す。プローブを省略したら該当Coreケースは未検証とする。結果DTO、操作記録不作成、dry-run不変更、ゴミ箱往復、内容/ID/属性/ACL/ADS、リンク先保全・ハードリンク共有、再帰・拒否・不明状態を確認する。Shell返却パスの照合を変更した場合は`Verify-LongPathFiles.ps1`のPrepare・VerifyDryRun・VerifyDeleteも行う。渡し方は[通常E2Eの検証範囲](../verification.md#通常e2eの検証範囲)に従う。
- フック解析: shell選択・文字列解析・拒否理由を変更した場合は`scripts/Verify-HookParsing.ps1 -ExecutablePath <今回のexe> -OutputDirectory <未使用の外部パス> -ReportPath <外部JSON> -ConfigPath <設定>`を実行する。検査用コマンドを直接実行せず、hookへのJSON入力で許可・拒否、fixture不変更、拒否理由の`reasonValid`を確認する。
- 旧データ移行: `scripts/Verify-FileRecordMigration.ps1`へ今回のexe、同じビルドのプローブ照合用3引数、真正な旧版exeを渡す。旧schema fixtureを新版で捏造せず、所有済み旧rootの直接Bin破棄、壊れたfile本文の非読取、非所有領域の保護、dry-run不変更・gate不作成、中断後の自動再送拒否・明示ackを確認する。
- 並行・待機: `scripts/Verify-ConcurrentDeletion.ps1`へ今回のexe、プローブ照合用3引数、新しい外部出力とreportを渡し、Coreのclaimと実CLI/MCPのロック待機・MCP進捗の分離を確認する。全preflight失敗時の保全・共有ハードリンク・worker上限・入力順・60秒超の待機は、記録なしファイルE2Eの該当ケースでも確認する。
- 削除待機キュー: キュー・実体照合・CLI/MCP入口を変更した場合は`scripts/Verify-DeferredDeleteQueue.ps1 -ExecutablePath <今回のexe> -ConfigPath <設定> -OutputDirectory <未使用の外部パス> -ReportPath <外部JSON>`を実行し、待機・取消・解放後の削除・stdio切断後の継続を[一時的なロック](../verification.md#一時的なロックとロード中dll)と照合する。同期削除の検証で代替しない。
- 再帰永久削除: 子の実体・時刻照合を変更した場合は`scripts/Verify-HardlinkEntryTimes.ps1`へ`-ExecutablePath`・`-RustProbePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`・未使用の外部`-OutputDirectory`・外部JSONの`-ReportPath`を渡す。CLI/MCPのハードリンク削除と別名の保全、Core境界での変更検知と診断値を区別する。
- レジストリ: `scripts/Verify-RegistryRecovery.ps1`と、native sessionの`Verify-RegistrySession.ps1`のPrepare・Start（`-AssertNativeWindows`）・Current・Runを使う。完全ACL/raw bytes・競合・transaction・snapshot保全・専用namespace/予算を確認し、current側6801拒否保全と明示native側の正常往復、実token・view/scopeを区別する。権限・KTM・viewの未検証を成功に数えない。
- 保護アクセス・診断: 保護レジストリのopen・privilege・view変更では`Verify-ProtectedRegistryAccess.ps1`と`Verify-ProtectedRegistryViews.ps1`、ファイルのアクセス拒否・削除後確認の診断変更では`Verify-AccessDeniedFiles.ps1`も実行する。API適合性probeとCLI/MCP E2Eを区別する。
- snapshot公開: 容量予約・シリアライズ・公開処理の変更では`scripts/Verify-RegistrySnapshotPublication.ps1`も実行し、実レジストリの往復検証と区別する（[レジストリ検証](../verification.md#レジストリの削除と復元)）。
