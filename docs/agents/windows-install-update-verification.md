# Windowsの導入・起動時更新・配信の検証

installer・起動時自動更新・配信を変更したときの検証。共通の方針は[ビルドと検証](windows-build-verification.md)に従う。

- 導入: installer・共通指示・登録解除の変更では`scripts/Verify-LatestInstall.ps1`を実行する。fixtureと実R2、保存内容と実ホストhook読込・承認・guide遵守を区別する。移行開始後に失敗しても旧binaryへrollbackせず、新exe/設定/登録を保全して同じCLIで再開できることを確認する。更新状態ファイルの分類は、使えない状態での停止（文言に状態ファイルのパス・product/schema/phase・実在する成果物のパスが出る）、手で退避（状態ファイルと成果物を導入先の外へ移動）した後の再導入と、次の起動時更新が延期されず進むこと（状態ファイルだけを退避してstageを残すと`An unowned update stage was preserved`で延期される対照を含む）、進行中phaseで待つこと、多重リンク・読めない状態の区別、キー名の大文字小文字・値の末尾の改行・`-0`の拒否を同ファイルのケースで確かめる。インストーラーは更新状態とstageを変更しない。
- 起動時更新: `integration/start-prunlet-mcp.ps1`・`src/rust/update/`・公開ZIPの生成や登録を変更した場合は、[導入検証](../verification.md#latestインストーラー)の起動時更新の範囲も確認する。公開と同じZIPによる複数回更新、使用中の延期、途中再開、登録改変の保全、容量上限を検証する。
- 署名付きマニフェスト: 照会・取得を変更した場合は、失敗時に何も適用せず現行版で起動すること、不正な署名・形式・runtime・キー・版・ZIPのサイズ/SHA-256の拒否を確認する。
- 更新テスト用ビルド: 起動時更新のR2応答の置換とテスト鍵の受理は`all(windows, debug_assertions, prunlet_windows_update_tests)`のビルドに限る。`RUSTFLAGS='--cfg prunlet_windows_update_tests -C debug-assertions=on'`を付けて`Publish-Prunlet.ps1 -IncludeVerificationProbe`で作り、製品ZIP・公開には使わない。`Verify-LatestInstall.ps1`はこのビルドでだけ起動時更新のケースを実行し、通常ビルドは未検証として不合格にする。
- 共通指示・stage: 共通指示の照合を変更した場合は、CRLF/LF差だけなら登録済み`PRUNLET.md`のバイト列を保持して更新でき、本文が異なれば保留することを確認する。未適用stageの認定・再利用を変更した場合は`Verify-UnappliedStartupStage.ps1`も実行し、完全更新との検証範囲の違いを明示する。
- 配信: 署名付きマニフェスト・R2への公開順序・鍵整合の関門・配信workflowを変更した場合は、[配信の検証](../verification.md#配信署名付きマニフェストr2の検証)の`scripts/Verify-ReleasePublication.ps1`と`cargo test --locked --lib`を実行する。偽のR2・テスト鍵での成功を、本番鍵・実R2の確認の代わりにしない。
