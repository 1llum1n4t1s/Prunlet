# E2E検証

Windows・Rustup/Cargo・MSVCビルドツール・PowerShell 7で実行する。ビルドは`scripts/Publish-Prunlet.ps1`へ外部の絶対出力先を渡す。CargoのtargetとTEMP/TMPをリポジトリ内へ出力しない。metadata・TEMP/TMP・fixture・reportも未使用の外部絶対パスへ隔離し、reportの親を先に作る。ここでの外部絶対パスは、リポジトリと`~/.codex`（`CODEX_HOME`）の外にある通常のドライブ絶対パスを指し、ドライブ文字は問わない。UNC・デバイスパスは使わない。ゴミ箱往復を確認するfixtureは、ごみ箱が有効（即時削除設定でない）ボリュームに置く。`-FixtureRoot`で指定できる。

検証用のCore境界は`Publish-Prunlet.ps1 -IncludeVerificationProbe`で生成するlibtest専用の`publish/prunlet-verification.exe`を使う。同時に作られる`prunlet_fixtures.dll`と`prunlet-support.exe`は検証専用で、製品ZIPには含めない。製品exeには障害注入の入口を含めない。`build-manifest.json`が同じRust入力・toolchain・環境設定・製品とプローブ・検証用ツールのhashを固定し、実行時にも入力と実物を照合する。CLI・MCPの実プロセス検証とCoreプローブの検証範囲は区別する。

各検証ではCLI・stdio MCP・hookの実プロセス、終了コード・stdout JSON・`passed`/`failed`を読む。skip・CaseFilter・準備だけの成功を全件合格にせず、権限・KTM・view・実offlineなど未検証の環境条件を明記する。今回の変更による結果と過去版の結果を混同しない。

保存先を利用者が明示した場合は、通常のファイル削除fixtureだけを`-FixtureRoot <既存のNTFS絶対ディレクトリ>`へ分離できる。`Verify-RecordlessFiles.ps1`、`Verify-RegistryRecovery.ps1`、`Verify-LatestInstall.ps1`と、native sessionのPrepareが対応する。ビルド・TEMP/TMP・report・復元metadataは引き続きリポジトリ外の外部絶対パスへ置く。共通helperは通常のdrive絶対パス、非reparse、リポジトリ/Codex home外、作成前後のvolume GUIDを確認し、一意な子ディレクトリだけを使う。

Windowsの`cargo test --locked --lib`では、`files::recordless`の`native_*`テストがゴミ箱の有効なボリューム上のfixtureを必要とする。TEMP/TMPが即時削除設定のボリュームにある場合は、ゴミ箱が有効なボリューム上の既存ディレクトリを環境変数`PRUNLET_NATIVE_RECYCLE_ROOT`で渡す（テストはその下に一意のfixtureを作る）。fixtureが即時削除設定のボリュームだとテストは黙ってskipせず明示的に失敗する（`native_spawn_failure_keeps_completed_effects_and_unstarted_targets`は環境変数による指定方法も示す。ほかの`native_*`は各テスト固有の文言で失敗する）。1件の失敗が直列化ロックを毒化して他のテストへ連鎖することはない。macOSの`PRUNLET_MACOS_UNIT_TEST_ROOT`と対になる条件である。

通常のゴミ箱往復にはゴミ箱が有効なボリュームを指定する。即時削除設定のボリュームで`recycled`の期待値を永久削除へ緩和しない。Recordlessの即時削除とボリューム不一致の専用ケースは、`-FixtureRoot`の指定にかかわらず出力先（`-OutputDirectory`）のボリュームで実行する。巨大ファイルの並行検証は実Shell通知2回を要求し、Coreの既知baseline通知は対象境界を検証して区別する。

CI（`dependency-validation.yml`）は、`scripts/New-CIImmediateVolume.ps1`で作る使い捨てのVHDXボリューム（そのボリュームだけに即時削除設定を付ける）を`-OutputDirectory`に、Cドライブのプロファイル配下の長い名前のディレクトリを`-FixtureRoot`に渡す。runnerの一時領域配下のfixtureはCREATOR OWNER由来のACEが明示ACEになり、ゴミ箱往復後にACLの並びが変わる。合格は失敗0件・skip 0件・選択した全ケースの実行を要求する。

即時削除設定のボリューム（Dドライブなど）を`-OutputDirectory`に使った場合の挙動はスクリプトごとに異なる。いずれも`-FixtureRoot`を持たず、fixtureを出力先へ置く。`Verify-MaintenanceTask.ps1`・`Verify-MaintenancePerformance.ps1`は`recycled`を厳密に要求し（後者は退避先が`$Recycle.Bin`配下であることも検査する）、ゴミ箱が有効なボリュームの`-OutputDirectory`が必要である。即時削除ボリュームでは事前検査ではなく該当assertionの失敗になる。`Verify-ConcurrentDeletion.ps1`はclaim・待機の境界を検証し、`recycled`と`permanently_deleted`の両方を受理するため、ゴミ箱往復は主張しない。`Verify-DeferredDeleteQueue.ps1`は一部ケースが`permanently_deleted`も受理し、ディレクトリの往復ケースは`permanently_deleted`だと合格にせず未検証（`unverifiedCases`）として記録する。

`Verify-LargeOperations.ps1`の既定経路は、現行の`Verify-RecordlessFiles.ps1`の大規模ケースだけを呼ぶ。`-FixtureRoot`でゴミ箱が有効な検証先を渡せる。現行の`-FileCount`は32,769〜65,535件で、通常の全件検証とは区別する。`-ProcessTimeoutSeconds`は従来と同じく既定1,800秒・委譲時の上限3,600秒で、削除CLIの待機へ引き継ぐ。`-LegacyCopyVerification`は廃止され、指定すると拒否する。真正な旧版exeを使う検証は`Verify-FileRecordMigration.ps1`の明示移行に限定する。

公開済みの最新版を確認する`Verify-LatestInstall.ps1 -CheckPublicHead`は、実R2の最新ポインタ（`https://prunlet.kagayoi.com/latest/win-x64.json`）を本番の公開鍵で検証して導入する。GitHubの認証・トークンは使わない。マニフェストが無い・拒否された・未署名の場合は配置先を変更せずに停止したことを確認し、reportの`publicHeadChecked`・`publicHeadSource`へ記録する。

## 通常E2Eの検証範囲

Codexセッションの削除失敗を調べる場合は、`<検証ビルドのprunlet-support.exe> scan-failures --days 3 --details`で既定の`~/.codex/sessions`を読み取る。`--root`でログ元、`--until <ISO日時>`で集計終端を固定できる。保存日ではなくイベント時刻を使い、Prunlet呼出し文脈のある非dry-run DTOの`failed`/`ambiguous`を出力イベント内で重複排除する。件数は失敗の観測数であり、証拠の再表示を含み、固有の操作数・不具合数ではない。非DTOの失敗候補と帰属不明DTOは別集計とし、元イベントの照合と隔離fixtureで原因を確かめる。ログ中のコマンドは実行しない。parserの境界は`<検証ビルドのprunlet-support.exe> scan-failures --self-test <未使用の外部絶対ディレクトリ>`で確認する。

フックのshell文字列解析は`scripts/Verify-HookParsing.ps1`に今回のexeと未使用の外部出力先・reportを渡して確認する。Mac向けSSH送信のヒアストリングを含む入力は実行せず、hookプロセスのstdinへJSONとして送り、許可・拒否、stdout/stderr、終了コードとfixture不変更を照合する。Codexの`Bash`とshell欠落、単独EncodedCommandの復号、認識した別名・不正値・外側wrapperの拒否、復号本文の直接削除と解析不能な展開、明示PowerShell、CMD、shell不明を区別する。SSH先での実削除を成功条件へ置き換えない。

`hook-posix.json`の156ケース（通過43・拒否113）は次の3層で確認する。拒否のケースは検知理由を固定する`reason`（POSIX規則が出す理由と検知token。`rm`の拒否は`deletion command; detected token "rm"; interpretation=POSIX`など）を持ち、検知理由を問わない合格を許さない。(1) `src/rust/protocol/hook/tests/posix_json.rs`の単体テスト`hook_posix_json_cases_hold_under_the_posix_rules_alone`が全ケースを`Mode::Posix`だけで直接検査する。通過は`Ok(false)`、拒否は`Ok(true)`かつ検知理由が`reason`を含むことを求め、検査不能のerrorは拒否の合格に数えない。全OSの`cargo test`（macOS実機を含む）で走り、他の規則が先に拒否して実プロセスでは隠れる形もここで区別できる。(2) `Verify-HookParsing.ps1`は実プロセスのhookへ全ケースを3ツール（Bash・`exec_command`・`functions.exec_command`、`shell=/bin/sh`）で流す。Windowsのhookは`sh`・`bash`・`zsh`のshell名を不明扱いにして候補解釈（CMD→PowerShell→POSIX）で検査するため、POSIX規則だけを確定して実行できない。拒否113件のうち12件（`windowsOtherRule`）はCMD・PowerShell規則が先に拒否するため`reason`の照合を省き、汎用の拒否理由だけを検査して、POSIX規則単独の確認は(1)に任せる。残り101件は3ツールとも`reason`を含むことまで確認する。期待値は`windowsPass ?? pass`で、`windowsPass`を持つのは1件（`quoted-search-data`）である。(3) Linuxの`Verify-LinuxFiles.ts`が全ケースを`exec_command`（`shell=sh`）とBashの実プロセスhookへ流し、通過は空のJSON、拒否は`reason`を含む理由を求める（非WindowsのhookはPOSIX規則だけを使うため、`windowsOtherRule`のケースも`reason`で照合する）。リポジトリを展開した状態で`bun scripts/Verify-LinuxFiles.ts`を実行し、`hook-posix.json`はスクリプトからの相対パスで読む。このLinux実行はGitHub提供ランナーでの公開フローで行い、開発ホストがWindowsの検証では未実行として記録する。macOS実機のhook実プロセスの定常検証は無く、(1)の単体テストだけがmacOSでも走る。

スパースfixtureは同一ビルドのRust検証専用DLLを使用し、manifestと実ファイルのhashを照合する。fixtureのAPIは`scripts/SparseFixtures.Common.ps1`から呼び、製品Coreと独立して検証する。

新しいファイル経路は、操作記録を作らずWindowsゴミ箱へ移す経路と、予約名の通常ファイル、Windowsのサイズ超過判定後、または対象ボリュームの即時削除設定とゴミ箱利用不可を確認した後に対象名を固定して削除する経路として検証する。旧schema 1〜4/6のファイル復元・圧縮・終了履歴runnerは廃止した。旧版exeで作ったデータは下記の明示移行検証だけに使用する。

- 予約名の通常ファイルについてCLI・stdio MCPの永久削除、dry-runの`would_permanently_delete`と不変更、通常名との混合・生存ハードリンク保全を確認する。予約名のディレクトリ・リンク・祖先とdevice構文は拒否し、preflight失敗や実体差し替えで無関係な対象を削除しないことを確認する。予約名ディレクトリの拒否ケースでは、すべての不変更確認後に、検証自身が作った既知IDの空・非reparseディレクトリだけを同じ親の未使用通常名へ正規化する。親と元実体を保持した非上書きrenameを使い、ID不一致・移動先既存時の保全、旧名の消失と新名の同一性を確認する。検証用の後始末であり、製品Coreの予約名拒否や削除方式を変更しない。正規化失敗は元の検証エラーと併記して失敗として残す。
- CLIの単一・複数・Unicode・長いパス・`--paths-file`・空フォルダー・明示再帰とdry-run、MCPの入力型・余剰property・1〜256件上限を実プロセスで確認する。件数・サイズの上限は、同期`delete`・`--dry-run`の1024件（`--paths-file`は4 MiB。ケース`cli-sync-path-limit-dry-run-and-delete`が1024件のdry-runと実削除、環境変数`PRUNLET_E2E_SYNC_SIZES`で計測用の件数を上書き）と、超過・4 MiB超の拒否で何も変更されず分割案内がエラーに出ること（`cli-sync-path-limit-exceeded-and-oversized-paths-file-preserve-sources`。キューの257件拒否は`Verify-DeferredDeleteQueue.ps1`の`cli-257-paths-refused-without-worker`とMCP enqueueの超過ケース）、MCP `delete_files`の256件の受理・257件の拒否と案内がMCPの説明・INSTRUCTIONSにあること（`mcp-path-count-limit-256-and-split-guidance`）で確認する。
  長いパスのShell短縮名を再現する場合は`Verify-LongPathFiles.ps1 -Phase Prepare -ExecutablePath <今回のexe> -BuildManifestPath <同じビルドのmanifest> -ExpectedBuildManifestSha256 <manifestのSHA-256> -OutputDirectory <未使用の外部絶対パス> -FixtureRoot <未使用の許可済み絶対パス>`を使う。生成された`paths.json`をCLIの`delete --paths-file`へ渡し、dry-runと実削除のstdoutをそれぞれ同出力先の`dry-run.json`・`delete.json`へ保存する。対応する`-Phase VerifyDryRun`・`VerifyDelete`にも同じexe・manifest・hash・出力先・fixture rootを渡し、実終了コードを`-CliExitCode`で渡す。元の完全名と解決後の完全名、既存の親・実体検査を維持し、File IDだけの一致へ緩和しない。検証は同ID・内容の新規ゴミ箱項目と対象外ファイルの保全を照合する。Windowsの`0x80270038`（ゴミ箱のパス深さ制限）は成功にせず、永久削除へ切り替えずに元対象とゴミ箱を確認する。
- ファイル結果が`dryRun`・`items`・`warnings`で、項目が`path`・`kind`・`status`・任意`error`だけを返すことを確認する。`recycled`・`permanently_deleted`・`would_recycle`・`would_permanently_delete`・`already_absent`・`failed`・`ambiguous`と終了コード/MCP `isError`を照合し、operationId・backupPath・hash・sizeを返さないことを確認する。dry-runでは予約名の通常ファイルの永久削除予定と、それ以外のサイズ超過による永久削除を予測できない旨を確認する。
- 実際の容量超過を起こす専用sparse fixtureをCLI・MCPで検証し、ファイル・フォルダーの元名の消失と今回分のゴミ箱項目、混合batch・生存hardlink・部分失敗の扱いを確認する。確認済みの即時削除設定とサイズ超過以外の失敗では永久削除せず、旧既定と設定済みの退避先を保護する。即時削除設定のボリュームは設定を変更せずCLI・MCPで通常サイズのファイルと再帰削除を確認する。Shellの直前とサイズ超過・ゴミ箱利用不可の通知後での差し替え・ロックを別々に確認し、Shellが別実体を移した場合は`ambiguous`を返すこととWindows側の副作用を区別する。
- `Verify-OversizeRaces.ps1`・`Verify-BeforeRecycleRace.ps1`・`Verify-BeforeRecycleSmallRace.ps1`は、同じビルドのexe・Rustプローブ・manifestとそのSHA-256と未使用の外部出力先を受け取る。実ShellとCore内部の境界を再現し、CLI・MCPの実プロセス検証とは区別する。証拠が一致したfixtureだけを清掃候補として残し、指定された経路で清掃する。
- `Verify-AccessDeniedFiles.ps1`には同一候補の`-ExecutablePath`・`-RustProbePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`と新しい外部の`-OutputDirectory`・`-ReportPath`を渡す。実効ユーザーの即時削除設定を候補Coreで確認できる、`-OutputDirectory`が属するボリューム上の新規fixtureを使い、設定自体は変更しない。CLI・MCPの各経路で、外部の共有handleを保持したroot・再帰中の子の条件と、ACLで削除前に拒否される条件を別々に確認する。前者はPOSIX削除により`permanently_deleted`で成功し、handleの保持中に元名（再帰時は要求root）が既に消え、同じ実体・ACLのままであること、解放後も名前が再出現しないことを照合する。受理後に元名が残った場合の診断（到達段階とentry名）は、E2Eでは再現できないため`files::recordless`の単体テスト`permanent_absence_check_reports_stage_and_entry_when_name_remains`で文言を固定する。診断を`ambiguous`へ分類する経路と、POSIX削除に非対応のファイルシステム（Win32 1・50・87）で従来の削除設定へ戻る経路は未検証である。ACLで削除前に拒否される条件では、全preflight失敗時の同一batchの他対象保全と、受理済みと誤表示しないことを確認する。想定外のゴミ箱移動では、照合できたfixtureの保持先を記録する。既存のBin照合はアクセス不能な項目を省略し得るため、一致0件だけで完全な不在を証明しない。不明・拒否のfixtureは自動再送しない。
- 実Shell・CLI・MCPを使わず、同一ビルドのCoreプローブでroot pinと読み取り拒否の固有境界を確認する別suiteが`scripts/Verify-RecordlessNativeBoundary.ps1`である。`-ExecutablePath`・`-RustProbePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`と新しい外部の`-OutputDirectory`・`-ReportPath`を渡し、file・directory・childと、読み取りは拒否されるが削除は許可されるfixtureの4ケースで、DELETE名前pinの保持中にrenameが拒否され解放後は成功すること、元のFile IDと内容・ACLが保全されることを確認する。`Verify-RecordlessFiles.ps1`のreportはこの境界を`unverified`として残すため、全件合格の根拠にはこのsuiteの実行結果を別に確認する。
- 共有ハードリンクのサイズ超過は`Verify-RecordlessFiles.ps1`のCLI・MCPとRustプローブ指定の競合ケースで確認する。`Verify-OversizeMixedHardlinks.ps1`・`Verify-OversizeHardlinkPermissions.ps1`は同一ビルドの`-ExecutablePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`、新しい外部の`-OutputDirectory`・`-ReportPath`と明示`-Execute`を渡し、通常Shellとの混合、単一・同一root・別rootのアクセス権不足を確認する。`-OutputDirectory`が属するボリュームが即時削除設定の場合は、許可済みの通常リサイクル可能なNTFSディレクトリを`-FixtureRoot`へ指定し、metadataとreportは外部に保持する。`Verify-OversizeParallelIndependence.ps1`・`Verify-OversizeRecycledHardlinkIndependence.ps1`は同一ビルドの`-ExecutablePath`・`-RustProbePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`、新しい外部の`-OutputDirectory`・`-ReportPath`と許可済みの通常リサイクル可能な既存NTFSディレクトリ`-FixtureRoot`を使う。実Shellのサイズ超過後、独立rootの同時pinと無関係な生存別名への書込みopenを同一sourceのtest-only Core境界で確認し、CLI・MCPの実プロセス検証とは区別する。権限不足で部分完了した結果の順序と状態を区別し、不明な削除を再送しない。
- 新規削除前後でPrunlet保存領域を比較し、操作manifest・PIDL・File ID・ACL snapshot・monitor・index・復元stageを作らないことを確認する。固定`maintenance.lock`と操作記録を区別する。通常削除・list・maintainが旧ファイル操作ディレクトリを走査しないことも確認する。
- 内容・File ID・ADS・通常属性・case-sensitiveな名前・ACLと、リンク先の保全・外部ハードリンク別名との共有を確認する。復元は今回fixtureのWindowsゴミ箱項目だけで行い、ゴミ箱全体の空化や既存項目の清掃は行わない。復元先に既存項目を作り、上書きせず競合を扱う。即時削除設定のボリュームでは、`cli-case-sensitive-immediate-delete`・`mcp-case-sensitive-immediate-delete`が、区別ありの親の下に`Case.txt`/`case.txt`と`Sub\`/`sub\`（中も区別あり）を持つ木と兄弟`Target`を作り（属性は通常tokenの`fsutil`で付ける）、`permanently_deleted`・両名の消失・兄弟の不変・ごみ箱に新しい項目が無いこと・記録が無いことを確認する。区別ありの兄弟`root`（`Root`と別の実体）も同じ親に置き、前後の不変を確認する。skipになるのは、即時削除設定を確認できない場合と、`cs-parent`に`fsutil`が属性を付けられない場合だけで、skip理由を出し、合格に数えない。`Root`・`Sub`・`sub`・兄弟`root`に付けられなかった場合は失敗にする。`cli-case-sensitive-directory-preserves-both-names`は、旧エラー文`Case-sensitive directory is not supported`、または`permanently_deleted`（`FixtureRoot`が即時削除設定のボリューム）が返れば失敗にする。
- preflight失敗時の全対象保全、独立対象の並行完了、同一対象・親子の排他、共有ハードリンク検出時の排他、入力順を確認する。MCPの要求枠とworker枠・進捗分離・EOF後の完了を区別する。競合のないCLIのstderr静穏、MCP数値tokenの型と値・単調な進捗・total不在・stderrとの本文と件数の一致、token省略時の通知なしも確認する。ロード中DLLの拒否時は元の内容・ID・属性・treeを保全し、解放後はWindowsゴミ箱との往復を確認する。
- 並行要求の境界は`scripts/Verify-ConcurrentDeletion.ps1`に同一ビルドの`-ExecutablePath`・`-RustProbePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`と、新しい外部絶対パスの`-OutputDirectory`・`-ReportPath`を渡す。process共通claimの3ケース、MCP token分離、4件の検証エラー後の5件目、および4件のbackend失敗後の5件目を確認する。Coreプローブと実CLI・MCPの範囲を区別し、旧file復元や性能比較を含めない。
- `restore`/`registry-restore`がファイルを復元せず、MCPの一覧が5ツールで`restore_files`を持たないことを確認する。hookの直接削除拒否・非削除入力通過・配置済みCLI案内・既存ホスト権限を確認する。

`scripts/Verify-RecordlessFiles.ps1 -ExecutablePath <今回のexe> -OutputDirectory <未使用の外部絶対パス> -ReportPath <外部JSONパス>`を実行する。追加オプションは実装済みスクリプトのparamと照合し、未実行のケース数を成功実績として記載しない。

## 旧復元データの明示移行

`scripts/Verify-FileRecordMigration.ps1`へ今回のexeと真正な旧版exeを渡す。旧schemaを新版で捏造せず、旧ファイルの退避root・操作記録が直接Windowsゴミ箱へ移り、sourceが不在になることを確認する。旧形式の展開・bundle・sidecar・保全コピー・復元互換を成功条件へ残さない。schema 6の元ゴミ箱項目は管理をWindowsへ委ね、metadataだけを整理する。

所有markerとroot layout（rootはあるがmarkerが無い所有不明storeを警告付きで保持し完了扱いにしないこと）、他config/privateBaseの保護、registry signal混在（gate取得前の検出はdry-run・適用とも`retained`で保持）、未知の非所有領域、壊れたfile本文の非読取、dry-run不変更、policy未指定stateからversion 2、更新後の中央旧領域非走査と後から現れたowned store回収を検証する。通常delete/list/maintainが旧ファイルrootを探索しないことも確認する。

固定gateのFlush後とShell成功直後に子プロセスを止め、自動再送拒否・registry利用の継続・明示ack後の再評価を確認する。不正gateをackで削除しないこと、dry-runがgateを作らないことを区別する。registry namespace・snapshot・完全ACL・scope・非上書き復元の検証は別途維持する。

## レジストリの削除と復元

保護アクセスのAPI適合性は`Verify-ProtectedRegistryAccess.ps1 -ExpectedSid <実効SID> -OutputDirectory <新しい外部絶対パス> -ReportPath <新しい外部JSON絶対パス> -AssertNativeWindows`で別に確認できる。実token・privilege復元・固定入力hashを記録し、専用volatile GUIDキーだけでACL拒否、backup/restore open、同一実体のKTM接続、完全security/raw bytesのstage/rollback、外部更新とcommitの競合、missing不作成、リンク拒否を検証する。削除APIを使わない適合性probeであり、Prunlet CLI/MCPの削除・復元E2Eを代替しない。medium tokenで権限がない場合はfixture作成前に停止する。リンクfixtureは再送せず、reportのパスを保持してhive unloadまで残す。

`Verify-ProtectedRegistryViews.ps1`には`-ExecutablePath`・`-ExpectedExecutableSha256`・`-ExpectedSid`・新しい外部の`-OutputDirectory`/`-ReportPath`・`-AssertNativeWindows`を渡す。独立したHKLM SOFTWAREの32/64 viewへ異なる生データを置き、CLI/MCPのbackupRestore view 32拒否で両方不変更、view 64削除・復元で32側と対象外の値が不変更になることを確認する。バックアップ／復元オプションではaccess maskとWOW64指定が無視され得るため、単に両viewを同じHKLM SYSTEMキーで試すだけでは分離の証拠にしない。このモードの対応は64bit OS・プロセスのview 64だけである。専用volatile fixtureは両viewとも保持し、拒否後に別方式で清掃しない。

通常のRegistryRecoveryの保護ACLケースは、CLI/MCPの実キー・値往復、完全security/class/raw bytes、既存の空既定値の非上書き、通常方式への自動切替なし、dry-run不変更、要求前後のtoken属性を確認する。native session側の既存キー往復はnormal/backupRestoreを同じ検証本体で実行し、brokerの要求・復元option伝播も確認する。Prepareは新しいnative helperも固定入力へ含める。

新しいexeのCLI・stdio MCP・hookを実プロセスで検証する。fixtureは利用可能なhiveの専用キー配下へ隔離して作成し、hive・view・実行権限をレポートへ記録する。HKCUでKTMを利用できない環境では、許可されたHKLMの専用fixtureで正系を検証し、HKCUの拒否・原データ保全と区別する。レポートと一時物は外部作業領域へ置き、親を事前作成する。終了コード・stdout JSON・`passed`/`failed`を読み、未実行の権限・view・KTMケースを合格扱いしない。

snapshotの公開境界は`scripts/Verify-RegistrySnapshotPublication.ps1 -ExecutablePath <今回のexe絶対パス> -ExpectedExecutableSha256 <exeのSHA-256> -RustProbePath <今回のRustプローブ絶対パス> -ExpectedRustProbeSha256 <プローブのSHA-256> -BuildManifestPath <同一ビルドのmanifest絶対パス> -ExpectedBuildManifestSha256 <manifestのSHA-256> -OutputDirectory <未使用の外部絶対パス> -ReportPath <外部JSON絶対パス>`で確認する。容量予約に使ったbytesと公開本文・owner長/hashの一致、private ACL、中断後のprefix再開、改変prefixの拒否と保全を検証する。これはmetadata fixtureによる保存境界の検証であり、実レジストリのtransaction・完全ACL・native session往復を代替しない。

- CLIのview欠落・重複・不正・未知引数・複数キー、MCPの余剰property・型不正を拒否する。値名はliteralで、空の既定値名（CLIの`--value-name=`を含む）と値+再帰拒否を確認する。
- キー・値・既定値・未知の型を含むuint型番号と生バイト列・Unicode名を往復し、キーごとのOwner/Group/DACL/SACLとMandatory Labelを含む生のセキュリティ記述子を完全一致で比較する。値復元で親ACLが変わらないことを確認する。
- 実在のMuiCacheを使わず、GUID fixtureへ6種類のパス形状の値名を作成する。CLI・MCPで名前をliteralのまま削除・復元し、型・生bytes・親の完全ACL・他の値の保持と、同名値が復元先にある場合の拒否・snapshot保全を確認する。コロン付きキー名は`C:#Program Files#Norton#Suite#NortonSvc.exe`と既存の`#`・`%5C`形状を往復する。
- 実効ユーザーの正規`Software\Classes`別名は、OSが解決する実体とREG_LINK bytesを照合したうえで、削除・復元と同じKTM transactionへ同一bytesの書込みをstageして保護する。`Software\Classes\PrunletE2E_<run GUID>`だけをfixtureにし、CLI・MCPの6種類の値名と直接のClasses子キーを32/64両viewで削除・復元する。型・生bytes・兄弟・完全ACLと直接`SID_Classes` backingを照合し、既存復元先の競合・snapshot保全を確認する。共有viewでの両view実行をview分離の証拠にしない。
- 実別名のREG_LINK bytes・完全ACLは正常往復の前後で一致させ、dry-runは最終書込み時刻と復元metadataも不変更とする。dry-runは書込み権限を検査するが同一bytes書込みをstageしない。実在のMuiCacheやその値は使わず、今回のCLIでGUID fixtureだけを清掃し、残存は`cleanup.remainingClassesPath`へ記録する。
- `-RustProbePath`と同一ビルドmanifest指定時は本番の`VerifyClassesAlias`・`GuardClassesAlias`を専用volatileリンクで検証する。通常キーの一致するREG_LINK bytesを拒否し、実リンクの解決、権限検査だけではbytes・時刻不変更、SetValue拒否時にstage前停止を確認する。同一bytesのstageと対象値の変更を同じtransactionへ入れ、最終`VerifyPinnedNames`後にfixtureリンクを外部writerで更新して、再確認を挟まない実KTM commitの拒否・対象値のrollback・受理済み外部bytesの保全を要求する。結果・native error・候補Rustプローブ SHAを`classes-guard-evidence.json`へ保存する。実OSのClasses別名の宛先差し替えは行わない。
- 同じCore境界ケースで、最終確認後に専用リンクを`NtRenameKey`し、受理時は元の名前へ別の実リンクを作る。renameのtransaction conflict拒否、またはcommit拒否と対象値rollbackを要求し、rename元・置換リンクのbytesを保全する。native errorと候補Rustプローブ SHAを`classes-rename-evidence.json`へ保存する。
- 通常リンクの拒否は通常fixtureとは別の`<run GUID>-link-probes` volatile rootで行う。fixture内だけを向く実リンクを対象とする要求・リンクを祖先に持つ要求、および通常キーの`SymbolicLinkValue`（REG_LINK）をdry-runで拒否し、リンク先を保持する。拒否されたリンクへ清掃APIを付け替えず、`cleanup.retainedVolatileLinkPath`へ残存を記録してログオフまたは再起動まで保持する。preflight後のリンク差し替えはこのケースで検証済みとしない。
- `core-incomplete-links-cannot-be-used-as-ordinary-keys`では、REG_LINK値をまだ持たない実リンクと、値を設定した後の同じリンクを、`OpenOrdinaryKey`で拒否する。未完成リンクのCLI応答は`already_absent`ではなく`failed`とする。保持rawリンクを親とする子のopenも`OBJ_DONT_REPARSE`により4395で停止し、通常キーの受理と対象の値・完全ACLの不変更を確認する。検証済みの通常handleを後続処理に使い、別handleの名前一致を古いraw実体へ転用しない。
- SACL実体がない子キーにも`SE_SACL_AUTO_INHERITED`だけがある階層を含め、ACLの不在・null・空を区別して制御フラグを完全一致で比較する。フラグ欠落を比較除外で回避しない。
- schema 5のpending・snapshot・metadata・ロックと操作ディレクトリが作成時から現在のユーザーSIDとSYSTEMだけのprotected DACL・現在ユーザーOwnerを持つこと、ACL改変時は読取り・復元・整理を拒否してデータを保持することを確認する。未知schemaの保全と、レジストリ専用namespace・保持制御を検証する。
- `SeSecurityPrivilege`不足・KTM非対応・レジストリリンク等はcommit前に停止する。未知のschema・metadataや検証できない復元記録は復元・整理を拒否して保全する。完全ACLを取得できる実行環境と、権限不足を期待する環境を分ける。自動昇格はしない。
- 既存キー・値・空の既定値への復元は競合となり、データを上書きしない。Owner/SACL・Mandatory Labelの適用失敗はrollbackして退避を保持する。commit後receipt未確定の不明状態は自動整理・復元を拒否してpayloadを保全する。
- 削除stage後に別の非トランザクションwriterが値やACLを更新する競合を確認し、受理された外部データがcommit失敗後も残ることを照合する。値復元もstage後の既存値検出・外部writer競合で上書きせず、snapshotを保全する。
- 保存境界と失敗時表示は`cargo test --lib registry::`の単体テストでも確認する（外部TEMPのfixture metadataだけを使い、実レジストリには触れない）。正式intentのrename後の予約削除失敗の非致命化、delete・restore失敗時のwarning分類、purge complete未公開記録の回収、外部の共有handle下でのmetadata名の消失、1件の名前確認失敗の隔離、書込み途中のstorage状態の`migration_required`を含む。昇格したpwshでレジストリE2Eを実行する場合は、`Verify-RegistryRecovery.ps1`に`-FixtureRoot`（ごみ箱が有効なドライブの絶対パス）を渡して記録なしファイルのケースを含め、`Verify-ProtectedRegistryViews.ps1`の`-ExpectedExecutableSha256`は大文字小文字を区別して照合する。旧版exeを渡さない実行では、旧版exe依存のcheckpointケースが失敗として記録され、成功に数えない。
- CLIの`restore`と`registry-restore`、MCPの`restore_registry`がレジストリ専用であること、ファイルIDの拒否、レジストリだけの7日・1 GiB予算と整理前後走査を確認する。
- `registry-acknowledge`は`Verify-RegistryRecovery.ps1`の`acknowledge-releases-pending-delete-without-deciding-outcome`で、結果不明（complete receipt欠落）の記録がある間は次の削除が拒否されること、dry-runが終了コード0で確認記録を作らないこと、`--apply`後に確認記録ができて次の削除が成功し再実行が`already_acknowledged`になること、restore・purgeが拒否のままpayloadのhashが変わらないこと、束縛が崩れる（receiptを戻す）と再び削除が拒否されること、続けて`registry-acknowledge`の再実行がdry-runで`would_retire_acknowledgement`、`--apply`で`acknowledgement_retired`を返して確認記録だけを取り除き、削除・restoreが通常どおり通ることを、実プロセスの終了コードとJSONで確認する。
- hookはレジストリ対象の`Remove-Item`・alias、`Remove-ItemProperty`・`rp`、`reg[.exe] delete`とwrapper・escapeを拒否する。`reg query`とechoの無関係な文字列は通過し、拒否応答に配置済みCLI/config・view・registry-restore・operationId保持があることを確認する。

最終書込み時刻・volatile寿命等の全状態保持を検証済みと扱わない。Codex実ホストでのフック読込み・共通guide選択・承認は、プロセスE2Eと分けて確認する。

明示native sessionでは、Codex側の通常CLI・MCPを実際に起動して同じnative scopeの値を削除・復元する。通常clientと専用の管理者clientの結果を分け、セッションの実際の起動tokenも記録する。同じSIDでも別ログオン識別子からの接続は拒否する。管理者セッションでの検証を通常tokenで起動したセッションの検証に数えない。通常clientの完全ACL権限不足は正常往復の成功に数えない。RPC後の`kind`、`allowedRoots:null`とvolumeパスのslash・末尾区切りを含む設定照合、期限切れ・未接続・capability/peer/scope/config改変、scope欠落の旧記録、接続断後のoperationId照合、60秒超の共通ロック待機とMCP進捗を確認する。元のMSIX仮想viewをnativeの同名キーと同一視せず、清掃不能なprivate fixtureを新規作成しない。

再現用の`scripts/Verify-RegistrySession.ps1`は、`-Mode Prepare -ExecutablePath <今回のexe> -RustProbePath <今回のRustプローブ絶対パス> -BuildManifestPath <同一ビルドのmanifest絶対パス> -ExpectedBuildManifestSha256 <manifestのSHA-256> -MoveExecutablePath <真正なschema 4旧版exe> -LegacyRegistryExecutablePath <真正なschema 5旧版exe> -LatestRegistryExecutablePath <真正な1.0.29のproducer exe> -OutputDirectory <未使用の外部絶対パス> -ReportPath <外部JSONパス>`で固定したscopeと入力を準備する。完全なStart・Runには`-MoveExecutablePath`・`-RustProbePath`・`-LegacyRegistryExecutablePath`・`-LatestRegistryExecutablePath`の4依存を必須とし、欠落はUACやnative起動前に拒否する。Currentだけを確認するPrepareでは任意指定を維持する。同じexe・出力先・レポートを指定した`-Mode Start -AssertNativeWindows`でdesktop Explorer経由の通常用・管理者用helperを非表示起動する。UACが表示された場合だけ利用者が同意し、同意を代行しない。実token・ログオンID・exe・作成時刻・期限・scope・設定を照合してStartを確定し、入力hashとread handle・claim/permit・nonce・親の生存を確認してRunへ渡す。Run permit前にはfixtureを作成せず、二重Start/Run・改変・期限切れ・取消・親終了・遅延起動を拒否する。UACの実際の取消と記録による境界検証は区別する。

`-Mode Current`は同じ引数で、既存の仮想SoftwareへのCLI・MCPのdry-run拒否と原本・metadataの不変更、hook subprocessを確認する。新しいprivate fixtureは作成しない。Start後の`-Mode Run`で往復・競合・完全ACL・切断後照合を実行する。fixture作成前に実際のCodex clientと通常セッションのログオンIDも照合し、不一致ならキーを作成せず停止する。通常・管理者でログオンIDが異なる接続は拒否され、サーバーの権限を借りないことも確認する。汎用brokerやタスクは登録しない。

HKCUの修正を完了とするには、同じ対象exeによるcurrent側の6801拒否時の保全と、明示native側のCLI・MCP正常往復の両方を照合する。HKLMの成功、公開の成功、未検証一覧への記録でこの条件を代替しない。

## latestインストーラー

更新バックアップも`OutputDirectory\update-backups`へ隔離し、`-UpdateBackupRoot`で実体のパスを渡します。実ユーザーの更新バックアップを検証用の保存先に使いません。
以下は`-IncludeVerificationProbe`で作成済みのビルド先を`$buildRoot`に指定して実行します。

```powershell
$latestRun = Join-Path '<外部の作業ディレクトリ>' ('latest-verification-' + [guid]::NewGuid().ToString('N'))
$latestReport = Join-Path '<外部のreportディレクトリ>' ('latest-verification-' + [guid]::NewGuid().ToString('N') + '.json')
$exe = Join-Path $buildRoot 'publish\prunlet.exe'
New-Item -ItemType Directory -Path (Split-Path -Parent $latestReport) -Force | Out-Null
pwsh -NoProfile -File .\scripts\Verify-LatestInstall.ps1 -ExecutablePath $exe -OutputDirectory $latestRun -ReportPath $latestReport -CheckPublicHead
```

R2の応答（署名付きマニフェストの封筒と、それが指す配布物）を、今回のビルド出力と作業ツリーの補助ファイルから`Package-PrunletUpdate.ps1`で作った更新ZIPと、テスト鍵で署名した封筒へ差し替え、実際のインストーラーの取得・照合・展開・配置・Codex登録を通すE2Eです。本番のURLは固定のまま、HTTP取得と署名照合だけを置換し、インストーラーの写しの公開鍵定数だけをテスト鍵へ置き換えます（封筒の鍵IDは本番のもの）。検証用ビルドは署名できないため、Authenticodeの判定結果だけを置換します。未署名の拒否は置換せず実際のWindows判定で確認し、署名者違い・タイムスタンプなしは置換した判定で確認します。最新ポインタの欠落、固定公開鍵以外の署名・非正規形・他runtimeのキーを指すマニフェスト、導入済み以下の版、マニフェストとZIPの長さ・SHA-256の不一致、`package.json`のcommit・runtime不一致、ZIPの不正経路・重複・リンク・欠落・余分なentry・内容改変を、導入先へ書き込む前に拒否することも確認します。`source-info.json`が起動時更新と同じ10項目で、R2の不変URLと取得したZIPを指すことを照合します。最新版の再解決、同一SHAからの導入、クローンに依存しない登録、旧設定の容量を一度だけ1 GiBへ移すこと、新規設定の移行印、移行後の明示容量と他設定・レジストリ復元データの保持、大小文字を変えた印・容量、設定だけ残る再導入、未知設定の拒否、設定ロック時の保全、制限DACLの保存と登録失敗時の設定バイト列・SDDL復旧、取得の失敗、製品更新の失敗時の復元を検証します。Codex設定がロックされて登録が途中で失敗した場合の復旧と、旧`allowedRoots`内外にある作業場所での導入も確認します。実ユーザーの配置先・Codex設定は使いません。設定検証が`validate-config`で走査・変更せず、全登録・旧backend退役後に明示移行することを確認します。移行開始後の失敗は旧binaryへrollbackせず新exe・設定・登録を保全し、同じCLIで再開できることを確認します。

起動時更新では、旧MCPが応答中の延期と終了後の切替、独立hookの応答、標準入出力とEOF、複数起動の排他、取得失敗時の旧版利用、切替・登録・移行途中からの再開を確認します。 配布と同じZIPから複数回更新し、補助製品の変更・据置・再変更、旧slotの実体再利用、schema 5記録の不変更を確認します。容量検査はファイルとディレクトリのADS、stateの一時出力を含め、上限拒否時に元データを変えないことを確認します。改変した登録・不正state・互換性を確認できない候補は保持して停止し、不明な清掃を自動再送しないことを確認します。起動時更新で適用済みの配置へ実際のインストーラーを再実行した後（別commit・旧overlay製品）も、更新状態とstageが変わらず、次のreleaseの起動時更新が延期されず適用されることをE2Eで確認します。更新状態が`idle`でない配置へ実際のインストーラーを再実行すると製品・更新状態・来歴を変えずに拒否され、`idle`へ戻せば導入できること、launcherが更新準備CLIの拒否理由を延期の文言へ含めることもE2Eで確認します。使えない更新状態ファイル（解析不能・未知のphase・未知のキー・キー名の大文字小文字違い・値の末尾の改行・`-0`など）では、インストーラーが何も変えずに停止し、文言に状態ファイルのパス・product/schema/phase（読めないものは`unknown`）・状態ファイルがないと更新が進めない成果物（`.prunlet-update-stage`など実在するもの）のパスを示すこと、状態ファイルだけを導入先の外へ移すとstageが残る間は次の起動時更新が`An unowned update stage was preserved`で延期され、成果物もすべて外へ移して再導入すれば次の起動時更新が延期されず適用されることを、E2Eで確認します。Rustの単体テスト（`cargo test --locked --lib`）は、取得失敗後のZIP再利用・未適用stageの置き換え・stateの共存検証・stateの公開の再試行と一時ファイルの回収・slotの再利用を、実体のあるfixtureで確認します。導入mutexの鍵は、`scripts/Dump-DotNetLowering.ps1`でPowerShellの`ToLowerInvariant()`を全コードポイント（サロゲートを除く）について書き出し、環境変数`PRUNLET_DOTNET_LOWER_REFERENCE`にその絶対パスを渡した`cargo test --locked --lib installation_key_lowering -- --ignored`で、Rust側の写像との一致を総当たりで確認します（基準なしでは成功扱いにしません）。隔離fixtureでの成功と、公開後の実ホストでの読み込み・hook信頼は区別します。

起動時更新のケースは、launcherが呼ぶRustの内部コマンド（`__check-release-manifest`・`__download-release-package`・`__prepare-release-package`）のR2取得を、通信なしのfixtureへ置き換えて実行します。この入口は`all(windows, debug_assertions, prunlet_windows_update_tests)`のビルドだけにあり（Unixの`prunlet_linux_update_tests`・`prunlet_macos_race_tests`と同じ形）、同じcfgのときだけテスト鍵`prunlet-release-test-1`を受理します。配布用のreleaseビルドには入口・環境変数名・テスト鍵が残りません。検証用ビルドは次のように作ります。`build-manifest.json`には`profile`が`release`と記録され、`RUSTFLAGS`は残らないため、このビルドを製品ZIP・公開や通常の検証の代わりに使いません。

```powershell
$env:RUSTFLAGS = '--cfg prunlet_windows_update_tests -C debug-assertions=on'
pwsh -NoProfile -File .\scripts\Publish-Prunlet.ps1 -OutputDirectory $buildRoot -IncludeVerificationProbe
Remove-Item Env:RUSTFLAGS
```

- `PRUNLET_WINDOWS_UPDATE_FIXTURE`（絶対パスのフォルダー）: `https://prunlet.kagayoi.com/latest/<runtime>.json`・`manifests/<版>/<runtime>.json`・`releases/1llum1n4t1s/prunlet/<commit>/<runtime>/<sha256>.zip`の3種類のURLを、URLのUTF-8バイト列のSHA-256（小文字16進）を名前にしたファイルから返します。該当ファイルが無ければ取得失敗として扱い、ネットワークへは出ません。
- `PRUNLET_WINDOWS_UPDATE_FIXTURE_VERSION`（厳密な`x.y.z`）: 版の新旧の判定に使う導入済みの版を、実行体の版の代わりにこの値にします。`Verify-LatestInstall.ps1`は導入済みexeの版リソースから毎回読んで渡します。

署名・正規形・runtime・版・commit・長さ・SHA-256の照合は置き換えず、本番と同じコードで確かめます。`Verify-LatestInstall.ps1`は、検査対象のexeにテスト鍵IDと入口の環境変数名が無ければlauncherを呼ばずに起動時更新のケースを不合格（未検証）にし、reportの`startupUpdateFixture`へ記録します。通常ビルドでの合格を起動時更新の検証として扱いません。

未適用stageを残した手動導入後の更新準備は、`scripts/Verify-UnappliedStartupStage.ps1 -ExecutablePath <今回のCLI絶対パス> -PublishDirectory <同じビルドのpublish絶対パス> -OutputDirectory <未使用の外部絶対パス> -ReportPath <未使用の外部JSON絶対パス>`で隔離検証します。配布用スクリプトで生成・照合した実ZIPを使い、実CLIのbegin・prepareと、今回のビルドにhash一致する新candidateのCore apply・補助製品適用・統合確認・移行完了を通し、旧製品の既定保持による`cleanup_pending`から次候補の準備へ戻れることを確認します。次候補eは直前候補dとexeが同一で、補助guideだけを変更したZIPです。HTTP取得だけを検証済みZIPと取得完了stateの配置で代替し、実ユーザーのCodex登録・Task Schedulerは変更しません。未署名の旧3製品だけPE overlayを加えた非実行fixtureで変更hashを作り、新旧stageの主stream更新とFile ID保持、slot再利用、準備の反復、state保存後owner更新前からの再開を確認します。未知hashの途中主stream、ADS・リンク・所有marker・未知内容・不整合stateは保持停止し、拒否理由と不変更を確認します。総容量上限は実CLIの追加予約要求で拒否を確認し、実容量超過やHTTPの部分取得再開の検証とは区別します。Coreの統合確認は実ホストの登録済み内容の検証を代替しません。適用済みstage（`cleanup_pending`）に手動導入（`ConvertTo-Json`整形・別commit・別製品hashの導入済み来歴）を重ねた後も、次releaseのbegin・prepare・新候補のCore適用・統合確認・移行完了が通り、`priorStageCommit`がstageのcommit、導入済みファイルがbegin・prepareで不変、stage補助のFile IDが不変（主stream上書き）、旧製品の退避が手動導入した製品になることを確認します。未適用の候補を準備した後に手動導入し、同じcommitでbeginした場合は`existing`と警告で導入済み来歴の基準を記録し直し、切替まで完了することも確認します。手動導入後のstageで、製品・`source-info.json`・`previous-auxiliary`・`previous-source-info.json`・所有印・stateのhashの改変がそれぞれ拒否され、拒否後に何も変わらないことで、照合が導入済み来歴からstate記録のhashへ移っただけで弱まっていないことを確認します。取得失敗（途中書込みのZIP）・適用済み来歴付き候補・基準付き候補が未適用のまま次のreleaseが来ても、旧候補のZIP名・slot・`prior_*`を引き継いで準備と実際の切替まで進み、旧ZIPの孤児を残さず同じ実体を主streamで上書きすること、未知のファイル・ディレクトリ・孤児ZIPはbyte単位とFile IDが同一のまま保持され容量にだけ数えられること、書込み中のslotが記録済みのgenerationのまま書き直されること、切替で`cacheBaseline`が消えることも確認します。固定名の現物の改変・ADS・リンク・所有印・孤立した`prior_*`・書込み途中の現物は、これらの受理側の変更の後も拒否され不変更であることを対で確認します。実登録と旧製品の物理清掃を含む複数回の完全更新・実ホスト検証は、この専用検証の対象外です。

定期整理はTask Scheduler境界を隔離して、毎日03:00と現在のユーザーのログオンの両トリガー、有効状態、`StartWhenAvailable`、電池使用時の実行許可、既存タスク設定の保持をXMLで検証します。PCの電源断・スリープ・ログオフを伴う取り逃し回復の実動作は、この検証の対象外です。Setup（Velopack）版のフックが登録する保守タスクは、`src/rust/app_update/task.rs`の単体テストで偽のTask Schedulerを使い、名前の契約・所有外の保全・旧導入からの移行と撤去・解除を確認します。実際のTask Schedulerと`schtasks.exe`は触れず、`velopack-test`ビルドも実タスクを扱わないため、実機での登録は未検証です。

更新タスクは同じ隔離境界で、conhost経由の非表示起動・`-UpdateOnly`の引数・保守タスクとずらした時刻とログオン遅延、所有済みタスクの引数だけの移行と利用者設定の保持、他者のタスクの保護、明示解除を確認します。`start-prunlet-mcp.ps1 -UpdateOnly`は、検証済みZIPを取得完了の位置へ置いてHTTP取得だけを代替し、Codex未登録の配置で次releaseへ実際に切り替えること（MCPを起動しない・最新なら変更しない）、保守exeの使用中は延期して解放後に再開すること、更新タスクの実行先が編集されていれば更新状態をidleのまま延期すること、更新タスクの登録失敗で両タスクと製品を戻すこと、Codex登録ありで登録が編集されていれば切り替えずに延期することを確認します。mainのインストーラーが更新タスク未対応の配布物（更新タスク導入前の最終リリースタグ`v1.0.42`の補助ファイル）を導入する場合に、タスクを登録しないことも確認します。実Task Schedulerからの非表示起動とPATH上のpwshの解決は、隔離fixtureではなく一時タスクで別に確認します。

非表示起動は`scripts/Verify-MaintenanceTask.ps1 -ExecutablePath <今回のCLI exe> -BuildManifestPath <同じビルドのmanifest> -ExpectedBuildManifestSha256 <manifestのSHA-256> -MoveExecutablePath <移行前のschema 4旧版exe> -OutputDirectory <新しい外部作業領域> -ReportPath <外部JSONレポート>`で、実Task Schedulerと保守専用exeを検証します。同じpublishフォルダーに`prunlet-maintenance.exe`が必要です。CLIのconsole subsystemと保守exeのGUI subsystem、旧タスクからの設定を保つ移行、保守以外のコマンドの拒否、期限切れ整理・保持対象の復元、失敗終了コード、所有者検証を確認します。`-PauseForWindowInspection`は旧・新タスクを専用lockで待機させ、別途ウィンドウを観測するための指定です。配置後も同じ登録タスクを手動起動して表示と終了コードを確認し、実際のWindows再起動と区別します。

`-CheckPublicHead`では実際のR2の最新ポインタも参照します。署名付きマニフェストが指す署名済み更新ZIPがあれば導入して署名と取得元を確認し、マニフェストが無い・拒否された・未署名なら配置先を変更せず停止することを確認します。検証用ZIPでの成功を、実R2からの導入成功として扱いません。公開後は実R2から導入し、`source-info.json`のリポジトリ・ブランチ・コミット・取得元のURL、配置済みexeの署名と登録先を照合してください。

共通指示の登録では、明示オプションなしの不変更、既存AGENTSの保持、配置済みexe・設定のbinding、既知の旧MCP優先ブロックとguideハッシュに一致する移行、冪等な登録と解除、利用者編集の保護、登録途中の失敗時の復旧を隔離したCodex homeで確認します。旧配置済みPowerShell backendの退役では、製品バックアップとCoreによるWindowsゴミ箱への削除を照合します。実ユーザーの共通AGENTS本文はこのE2Eで変更しません。実登録後は、専用guide・管理マーカー・bindingの保存内容、新しいチャットでの読込、最初からCMD CLIが選ばれた実動作を分けて確認してください。

## 配信（署名付きマニフェスト・R2）の検証

`scripts/Verify-ReleasePublication.ps1 -OutputDirectory <未使用の外部絶対パス>`は、実R2・本番鍵・実ネットワークに接続せず、偽のR2（`scripts/release-test-fixtures/FakeR2Handler.cs`）とテスト用の鍵対（`prunlet-release-test-1`。本番鍵ではない）だけで配信側を確かめる。確認する項目:

- 封筒と署名: .NETのECDsaと`openssl dgst -sha256 -verify`の両方で検証できるDER署名であること。改ざん・形式違反・別鍵・本番の信頼での検証を拒否すること。
- 公開の順序: 配布物→公開URLでの照合→版マニフェスト→最新ポインタ→固定名で、create-onlyとETag条件付きの置換を使うこと。後退・同版の内容違い・payloadの不一致・既存マニフェストの署名不正・鍵の取り違えが、R2への書込み0件で失敗すること。
- 鍵整合の関門: 必須の3か所（Rust・`Install-Prunlet.ps1`・`Install-Prunlet.sh`）がすべて一致すれば成功し、不在・不一致・重複で失敗すること。launcherは定数を持たなくても成功し、持つ場合は一致が必要であること。実リポジトリの定数が本番の公開鍵と一致すること。
- Linux・macOSの配布物の中身の検査、Velopackの配信順序・後退防止、`publish-r2.ps1 -DryRun`。

失敗が1件でもあれば終了コード1になる。skipは件数を別に表示し、成功に数えない。Rustの`cargo test --locked --lib`は、配信側が作った封筒（`scripts/release-test-fixtures/sample-envelope.json`）を受理することと、改ざん・形式違反・runtime違い・キー違い・後退の拒否を確かめる。本番鍵での署名と実R2への公開は、これらの確認に含めない。

## Setup（Velopack）の梱包・配信の検証

Velopackの梱包・検証・配信の各スクリプト（`scripts/velopack/`）は、実機の導入・実R2・実署名に触れずに確かめる。`vpk` 1.2.161が必要。出力先はリポジトリ・`~/.claude`・実機の導入先の外の新しい外部ディレクトリにする。

```powershell
# 通常のビルド出力（Publish-Prunlet.ps1）を使い、未署名・テスト用packIdで梱包する。
pwsh -NoProfile -File .\scripts\velopack\pack-windows.ps1 -WorkDirectory <空の外部ディレクトリ> -PublishDirectory <build>\publish -PackId PrunletVelopackTest
pwsh -NoProfile -File .\scripts\velopack\verify-windows.ps1 -PackagesDirectory <work>\packages -ExpectedVersion <版> -PackId PrunletVelopackTest -ReleaseAssetsDirectory <新しい外部ディレクトリ> -ScratchDirectory <既存の外部ディレクトリ>
pwsh -NoProfile -File .\scripts\velopack\publish-r2.ps1 -PackagesDirectory <work>\packages -PackId PrunletVelopackTest -CommitSha <40桁SHA> -DryRun -CurrentFeedPath <現行フィード相当のJSON>
```

- 梱包: nupkg・Setup（固定名・版付き）・`releases.win.json`・`assets.win.json`・`RELEASES`ができ、`lib/app/`が契約のエントリ集合（`prunlet.exe`・`prunlet-maintenance.exe`・`LICENSE`・`Squirrel.exe`・`Prunlet_ExecutionStub.exe`・`sq.version`）になること。nupkg内の`prunlet.exe`・`prunlet-maintenance.exe`が入力のpublishとバイト列まで同一であること（vpkが製品exeを書き換えない）。本番のpackIdは、`-PackVersion`がexeの版と一致しない梱包を拒否する。`Squirrel.exe`の製品名は`Velopack`（版1.2.161）、実行スタブは製品exeの版リソースを引き継ぐので、製品名・版の照合は製品exe 2つだけに適用する。vpk自身の作業領域は`TEMP`を見ず`%LOCALAPPDATA%\Temp\velopack`に作られる（梱包後は空）。`verify-windows.ps1`は展開したPEを`-ScratchDirectory`（CIは`RUNNER_TEMP`）に残し、削除しない。
- 検証（`verify-windows.ps1`）は、余分なエントリ（ps1・`prunlet-hook.exe`・サブディレクトリ）・フィードとnupkgのSHA-256／Size不一致・複数のnupkg・製品版の不一致・署名必須での未署名を、それぞれ配信前に拒否する。署名の成功経路（Valid・CN・タイムスタンプ）は、Sigiluneで実際に署名した一式でしか確認できない。実署名は本番の署名を最小限にする方針に従い、本人の許可があるときだけ外部の一時ビルドで行う。
- 検証は`packages\`の外へnupkgのSHA-256ファイル（`-ReleaseAssetsDirectory`）を作る。これは保存物とやり直し時の整合確認に使うだけで、クライアントの信頼の基点はR2の署名付きマニフェスト`manifests/<版>/velopack-win-x64.json`である。
- 配信計画（`-DryRun`。実バケットへ接続せず、署名鍵も不要）は、署名付きマニフェスト（create-only）がnupkgより先、版付きの成果物のcreate-only、`releases.win.json`（フィード）が版付きの成果物の直後、固定名のSetup・assets・RELEASESがその後であることを表示する。`-CurrentFeedPath`で渡した現行フィードが古い・無い・空なら通常、同じ版なら固定名を置かずに版付きの照合だけ、新しい版なら失敗、JSONとして読めなければ失敗する。実際のR2のGET・PUT・照合とマニフェストの署名は、実バケットへ書かないこの確認の対象外で、`scripts/Verify-ReleasePublication.ps1`の偽のR2による配信順序・後退防止の検証と区別する。
- 署名テンプレート: `vpk pack --signTemplate`が、空白を含むコマンド（先頭トークン）・空白を含む引数でも`{{file}}`を1つの引数として1ファイルずつ渡すこと、コマンドが終了コード1を返すと`vpk pack`が失敗することを、署名しないスタブで確認する（vpkは製品exe・`Squirrel.exe`・実行スタブ・Setupの各ファイルでテンプレートを呼ぶ）。署名済みのexeを再署名しない分岐は、本番の証明書がないと実行できない。
- クライアント側の適用前検査（Rust）と、本スクリプトの検査は同じ条件（署名者CN・タイムスタンプ・製品名・版・エントリ集合・machine）。エントリ集合の許可名を変える場合は両方を同時に変える。

隔離E2E（`scripts/velopack/e2e-windows.ps1 -OutputDirectory <新しい外部ディレクトリ>`）は、`velopack-test`機能付き・未署名のビルドを3版（既定9.0.0・9.0.1・9.0.2）作り、Setupで導入して更新・延期・拒否・アンインストールまで通す。版ごとに別のビルドが要るため、ソースを作業フォルダーへ複製してパッケージの版だけを書き換えてビルドする（元のリポジトリは変えない）。初回はフルビルドで十数分かかり、再実行はビルドと梱包を再利用する。テスト用packId`PrunletVelopackTest`・外部の`--installto`・隔離した`LOCALAPPDATA`・`APPDATA`・`USERPROFILE`・`CLAUDE_CONFIG_DIR`・`CODEX_HOME`と`PRUNLET_VELOPACK_TEST_*`（データ・ホーム・APPDATA・ローカルフィード・署名付きマニフェストの隔離フォルダー・専用ハイブ）を使い、実機の`%LOCALAPPDATA%\PrunletApp`・旧導入・スケジュールタスク・`~/.claude`・Toolportの実registry.json・HKCU Runの実値に触れず、ウィンドウを出さない。実レジストリに書かれるのはSetup自身のHKCU `Uninstall\PrunletVelopackTest`だけで、開始前の不在・アンインストール後の消去を確認する。このスクリプトは削除を行わない。確認する項目:

- 導入: hook複製（rootの外・`current\prunlet.exe`と同一）、設定の自動書換え（`settings.json`・`CLAUDE.md`・`powershell-guard.ts`は旧パスだけが置換され他は不変、元のバイト列のバックアップが1つ、`PRUNLET.md`とToolportの扱い、Toolportの旧launcher登録は直接起動へ）、新規利用者のconfigとrecovery、`setup status`、専用ハイブへのRun登録。
- 更新2回（9.0.0→9.0.1→9.0.2）の間、別プロセスでhookを連続実行（`e2e-hook-loop.ps1`）し、deny以外の応答・起動失敗が0件。hookのループが複製を掴んでいる間は更新フックが置換できず旧hookを残して延期し（`needsRetry`）、ループを止めた後の`setup repair`で新版へ置換される経路も確認する。更新後に設定が変わらず、バックアップが増えない。
- 悪性フィード: 更新器`lib/app/Squirrel.exe`を差し替えたnupkgとDeltaの資産を載せたフィードで、`update-check`が`failed`（クライアントは取得を`state\incoming`で自前に行い、検査に通るまで`packages\`へ移さない）、導入先の`Update.exe`がバイト単位で不変、`packages\`が空、`incoming`が空、Deltaが取得されない、続く`update-apply`は`nothingPending`であること。
- 署名付きマニフェスト（R2の`manifests/<版>/velopack-win-x64.json`をテスト鍵で隔離フォルダーに再現）: 取得時（`update-check`）はSHA-256の不一致・欠落・信頼しない鍵の署名のどれも`failed`で、`packages\`・`incoming`へ何も置かない。取得後に基点が変わった場合の適用時（`update-apply`）は、不一致が`untrusted`（終了コード2）、欠落・署名不正が`deferred`で、どれも適用しない。
- M1: hook複製の内容を壊す・複製が無い状態でMCPを起動すると、導入処理の再試行で現行の`prunlet.exe`と同じ内容に再配置される。
- M3: 別の版を指す新しい適用中マーカーは新規起動を拒否し（終了コード1）、猶予（20秒）を過ぎてUpdate.exeが動いていないマーカーは放棄として消えて起動できる。
- L3: `auto_update`が無効でも、`update-apply`は`disabled`を返したうえでログオン時の保守（`maintenance`）の結果を続けて報告する。
- MCPを直接起動したままの`update-apply`は`busy`（`locked`）で、MCPは強制終了されず、入力を閉じると終了コード0で終わる。止めてから`applied`になり、新版へ切り替わる。
- アンインストール: テスト用のRun値（専用ハイブ）とHKCUのUninstall登録が残らない。hook複製はホスト設定から参照されている間は残す。

署名の成功経路・実R2・本番鍵の署名は対象外で、梱包・配信スクリプトとこのE2Eの成功を、実署名した一式の確認の代わりにしない。

## 一時的なロックとロード中DLL

`scripts/Verify-HardlinkEntryTimes.ps1`で、ハードリンクの列挙時刻が古い場合のCLI/MCP削除と外部別名の保全、全兄弟の基準捕捉後に後続の子を更新した場合の停止を確認する。多数の入力rootが同じ少数の実体を共有するケースでは、CLI・MCPそれぞれ256入力と外部1400別名を使い、自己削除のinspection解放に伴う時刻更新を外部変更と誤判定しないこと、外部別名のID・ACL・属性・全streamを保持することも確認する。`-FixtureRoot`は通常検証と同じ外部fixture境界で検証し、ビルド・metadata・JSON・reportはリポジトリ外の出力先（`-OutputDirectory`・`-ReportPath`）に置く。差し替え試行が共有違反で阻止された場合は元内容の保全と削除の正常完了を確認し、別IDの拒否と診断値はCore境界で別に検査する。エラー内の子の絶対パス、列挙値・基準値・実測値・期待変更時刻も検査する。Core境界には候補RustプローブとSHA-256を明示し、CLI/MCPの実プロセス結果と区別する。

60秒超の共通ロック待機と解放後の続行、待機中の元対象・レジストリsnapshot保全を確認する。CLIのstderr通知とstdout JSON、MCPのtoken付き進捗と最終応答後の通知抑止を確認する。固定ロックを削除して競合を回避しない。

使用中DLL・ファイルの拒否では、元対象の内容・ACL・属性を変えず、永久削除・コピーfallback・利用プロセス停止をしないことを確認する。通常ファイルの保持元はRestart Manager、CLI/MCPのロード済みDLL保持元はモジュール照会により、`error`に保持元PIDとファイルパスが返ることも確認する。`ambiguous`の同じ削除を再送せず、元対象とWindowsゴミ箱を照合する。

ロード中DLLの検証は、削除前にloaderのモジュール一覧へfixtureの完全パスが現れることを確認する。削除後は元対象・ゴミ箱・操作記録の保全を先に検査し、その後に保持元PID・パスの正の観測を判定する。通常属性のDLLを使う`cli-loaded-dll-held-writable`・`mcp-loaded-dll-held-writable`は、確認済み即時削除設定の出力先ボリュームで固定削除の拒否を再現し、native error 5と`Failure entry`の子ファイル絶対パス、rootのままの結果DTOを確認する。再帰中の失敗は要求rootの`Target`と失敗entryを区別し、保持元診断はそのentryを対象とする。時間上限による未特定を成功へ読み替えない。

case-sensitive属性の準備で通常tokenの`fsutil`が拒否された場合は、新しいfixtureに対して`Verify-RecordlessFiles.ps1 -CaseFilter cli-case-sensitive-directory-preserves-both-names -CaseSensitiveSetupHelperPath <scripts/Enable-VerificationCaseSensitive.ps1の絶対パス>`を明示できる。通常のexe・外部出力・report・許可済みfixture rootの引数も渡す。helperは同じユーザーの管理者tokenで、作成済みの空fixture1個のflagだけを設定し、実体ID・ACL・属性の不変を確認する。UAC表示の有無はOSポリシーに従い、設定は変えない。削除・ゴミ箱照合・復元は元のrunnerの通常tokenで行い、大小文字2名の別IDと内容に加え、Bin内・復元後のcase-sensitive flagも検査する。WSL機能やACLの変更、製品の自動昇格は行わない。即時削除の`*-case-sensitive-immediate-delete`は、このhelperを使わず通常tokenの`fsutil`で属性を付ける。

明示キューは`scripts/Verify-DeferredDeleteQueue.ps1`で、CLIの`delete-queue`・`delete-queue-status`・`delete-queue-cancel`と、stdio MCPの既存`delete_files`のenqueue・status・cancelを実プロセスで確認する。共有・ロック違反中の保全と解放後の一度だけの削除、`pending`の取消と開始後の取消拒否、完了結果の1時間保持と失効、worker上限8件（完了保持中を含む）・256パス（超過はworkerを起動せず分割案内つきで拒否し、CLI・MCPの両方で確認する）・照合対象4096項目・IPC入力1 MiBの上限、親や対象の差し替え、再帰範囲の追加・削除での中止を確認する。待機期限は設けない。削除開始後の失敗・不明結果とworker消失・IPC切断を自動再送しないこと、受付後のstdio切断でも継続すること、操作記録を作らないこと、通常の同期削除とMCPの5ツールを維持することも確認する。取消要求の受理だけを削除の取消完了やrollbackと判定しない。

## 削除性能の比較

変更前exeと同じ対象・条件で複数回測定し、試行値・中央値と内容・IDの保持を確認する。旧コピー方式の性能を新経路の値として流用しない。大量対象も同じrecordless経路で検証し、復元操作はWindowsゴミ箱の今回fixtureへ限定する。

## 復元データの自動整理

レジストリschema 5だけの期限・容量・purge・maintain、事前容量走査・整理前後走査・単一超過時の予算・破損保全を確認する。Windowsゴミ箱の新ファイルと移行待ち旧ファイルは予算に含めず、通常保守で旧rootを探索しない。

本人の明示依頼・承認がある場合だけ`scripts/Verify-MaintenancePerformance.ps1`に同一ビルドの`-ExecutablePath`・`-BuildManifestPath`・`-ExpectedBuildManifestSha256`、真正旧版の`-BaselineExecutablePath`、新しい外部の`-OutputDirectory`・`-ReportPath`を渡す。起動時保守の性能は、旧ファイル数を増やしてもレジストリ専用namespaceの走査へ限定されることを計測する。明示移行時間と定常保守時間を分け、CLIの計測を実ログオン全体の改善と混同しない。通常容量走査と`--audit-records`による完全監査を区別する。

## 検証後の保持と清掃

結果と再現方法は会話内へ残し、再検証に必要なJSON・入力・ログだけを外部作業領域へ保持する。今回のfixtureだけを対象として、利用中プロセス・リンク・混在を確認してからPrunletで清掃する。ゴミ箱全体を空にせず、旧領域や不明な残存データを手動削除しない。保全対象・未清掃パス・理由・再開条件を報告する。
## Apple Siliconの検証

macOSの通常ビルドで `Verify-MacRecordlessFiles.py` を実行し、Trash往復、CLI・stdio MCPの終了コード、リンク先、切断後の待機キューを照合する。このスクリプトにhookのケースは無い（`hook`・`PreToolUse`・`permissionDecision`を含まない）。macOSでもhookは有効だが、判定は`Verify-HookParsing.ps1`（Windows）と`Verify-LinuxFiles.ts`（Linux）で確認し、macOS実機のhook実プロセスは未検証として記録する。隔離の `PRUNLET_MACOS_UNIT_TEST_ROOT` を指定し、`cargo test --locked --lib -- --test-threads=1` でMach資源・ディレクトリ境界も確認する。Mach IPCと競合を注入する `Verify-MacQueueIpc.py`・`Verify-MacRaceBoundaries.py` は `RUSTFLAGS='--cfg prunlet_macos_race_tests'` のデバッグビルド専用で、配布用ビルドと分ける（Windowsの同じ役割は`prunlet_windows_update_tests`。[latestインストーラー](#latestインストーラー)を参照）。

起動時更新は、上記のデバッグcfgで作成した別バージョン・別コミットのA/B/Cを同じDeveloper IDで署名・公証する。Aの実行ファイルとB/Cの公開形式ZIPを `bun scripts/Verify-MacStartupUpdate.ts <新規の外部ディレクトリ> <Aのexe> <BのZIP> <CのZIP>` に渡す。R2の応答（最新ポインタの封筒と、それが指す不変キーの配布物）だけをローカルのfixtureに置換し、封筒はテスト鍵（`prunlet-release-test-1`）で署名する。マニフェストの検証・Developer IDの署名・ZIP・stdio・排他・置換は製品の経路で確認する。配布用ビルドにはこの応答置換とテスト鍵の受理を含めない。
## Linuxの検証

GitHub ActionsのGitHub提供ランナー（x64は `ubuntu-24.04`、ARM64は `ubuntu-24.04-arm`）で両アーキテクチャをビルドする。配布tar.gzをそれぞれ外部へ展開し、各CPUのランナーで `bun scripts/Verify-LinuxFiles.ts <prunletの絶対パス> <新規の外部出力先>` を実行する。ARM64環境でx64を検証する場合は、末尾に次を追加する。

```text
<検証済みqemu-x86_64の絶対パス> /usr/x86_64-linux-gnu/lib/ld-linux-x86-64.so.2 --library-path /usr/x86_64-linux-gnu/lib
```

動的ローダーを直接指定し、`-L` でルートディレクトリの解決をsysrootへ変えない。専用の `XDG_DATA_HOME` で、元名・Trash内のinode・復元後の内容を照合する。CLIとstdio MCPの終了コード、フックの拒否、別マウント・リンク・設定の保全も確認する。

起動時自動更新は、各CPUでバージョンとコミットが異なる3世代を、`RUSTFLAGS='--cfg prunlet_linux_update_tests'` を指定したデバッグビルドとして用意する（Windowsの起動時更新は`prunlet_windows_update_tests`で、[latestインストーラー](#latestインストーラー)の手順を使う）。CPUをエミュレーションする環境向けのfixtureは `CARGO_PROFILE_DEV_OPT_LEVEL=2` を指定する。後の2世代は公開物と同じustar形式のtar.gzにする。 `bun scripts/Verify-UnixStartupUpdate.ts <新規の外部出力先> <初期実行体> <2世代目のtar.gz> <3世代目のtar.gz>` をCPUが一致するLinuxランナーで実行する。これはR2の応答（テスト鍵で署名した最新ポインタの封筒と配布物）だけを隔離fixtureに置き換え、マニフェストの検証、通常MCPのstdio・実行体の交換と引継ぎ・設定と復元領域の保全を確認する。x64のビルドと、実行体の再起動を含む更新の検証は `ubuntu-24.04` で行う。
