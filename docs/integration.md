# Codexとの連携

PrunletはWindows向けCLIとstdio MCPを同じexeで提供します。Codexの`PreToolUse` hookは同じビルドから配置した独立exeで入力を検査し、認識した直接削除を拒否してCLI手順を案内します。入力の自動置換や削除は実行しません。PowerShellはMCP起動時の更新確認と導入・登録・ビルド・E2Eで使います。

## 準備

通常は[READMEのlatestインストール手順](../README.ja.md#インストールと更新)を使います。`https://prunlet.kagayoi.com`の署名付きマニフェスト（`latest/<runtime>.json`）を固定の公開鍵で検証し、それが指す署名済みの更新ZIPを取得・照合して、exe・連携スクリプト・共通指示を`%USERPROFILE%\.local\Prunlet\bin`へ配置します。`-RegisterCodex`で下記の共通登録も実行できます。ローカルクローン内のファイルを実行元に登録しません。

登録後のMCP起動時には配置済みの起動スクリプトが、Rustの内部コマンドで同じ署名付きマニフェストを検証し、導入済みより版が大きい場合だけ候補を準備します。候補の3つのexeはAuthenticodeと製品版（`<版>+<commit>`）を確かめてから切り替えます。GitHubの認証は使いません。配布元をR2の署名付きマニフェストへ移す前の版（GitHub Releaseで配布していた版）は新しい版を検知できないため、同じインストーラーを一度だけ再実行して再導入します。旧MCP・保守プロセスの使用中は切替を延期し、フック用exeは切替中も独立して動作します。更新状態・候補の所有と互換性を確認できない場合は保全し、自動再送や旧版への無条件な巻戻しを行いません。レジストリの移行が必要な更新では新しいexeで既存の明示移行を完了させ、復元記録を維持します。最初の導入・既存の旧フック定義からの移行にはCodexでのフック信頼が必要です。

## エージェント共通指示

`-RegisterCodex -RegisterAgentInstructions`を明示すると、Codex homeの`PRUNLET.md`を配置し、共通`AGENTS.md`の先頭へ管理マーカー付きの参照と、配置済みexe・設定の絶対パスを追加します。各リポジトリへの記載は不要です。ファイル・フォルダー削除では最初から`cmd.exe`・`login: false`のPrunlet CLIを使います。空白・Unicode・多数・長い対象パスは`--paths-file`で渡します。exe・設定のパス自体をCMDで安全に表現できない場合は、実行前に同じCoreのMCPを選びます。拒否された削除を別shellやPrunletへ付け替えて再試行しません。

1回に渡せる件数は、Windowsの同期`delete`・`delete --dry-run`が1024件・`--paths-file`4 MiB、macOS・Linuxの同期が`--paths-file`で256件・1 MiB（`-- <paths>`はCoreの4096件まで）、MCPの`delete_files`と`delete-queue`が256件です。上限を超えた要求は何も変更せず全体が拒否され、エラーが「ポリシー拒否ではない入力上限」であることと分割方法を示します。エージェントへの分割手順（同じ一時フォルダーへ分けた配列ファイルを置く、フォルダー全体が許可されている場合だけ親を`--recursive`で1件渡す、実行後の`failed`・`ambiguous`は再送しない）は共通指示`PRUNLET.md`に置いており、ここでは複製しません。上限の根拠は[削除と復元のデータフロー](../DESIGN.md#削除と復元のデータフロー)を参照してください。

この登録は共通AGENTSの専用ブロックを変更するため明示オプションにしています。旧ファイル専用CLIブロックと旧MCP優先ブロックは既知の正確な内容とguideのハッシュを照合して移行します。既存本文を保持し、重複・不完全な管理マーカーや利用者が編集した指示を検出した場合は自動更新を拒否します。更新時に登録が途中で失敗した場合は、MCP・hookに加えてAGENTSと専用指示も復旧対象になります。

共通指示を登録した導入は更新時も同じオプションを渡します。オプションを省略した更新では共通指示は不変更です。その間に配置済みguideだけが更新された場合、古い共通指示を編集済みの指示と区別できないため、自動更新・解除は停止することがあります。

配置済みアプリに初めて共通指示を登録する場合は、次のhelperも利用できます。

```powershell
$bin = Join-Path $env:USERPROFILE '.local\Prunlet\bin'
$instructionBackup = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) ('Prunlet\Backups\instructions-' + [guid]::NewGuid().ToString('N'))
& (Join-Path $bin 'install-agent-instructions.ps1') -SourceGuidePath (Join-Path $bin 'PRUNLET.md') -ExecutablePath (Join-Path $bin 'prunlet.exe') -ConfigPath (Join-Path $env:USERPROFILE '.local\Prunlet\config.json') -BackupDirectory $instructionBackup
```

RTKの共通指示と同様、エージェントのツール選択を案内する方式です。フックによる直接削除の拒否や、将来の全呼び出しの強制とは区別してください。

## 手動の設定準備

既存の管理済み配置がGitの祖先配下にある場合だけ、導入スクリプトの`-UpdateManagedInstallation`を明示できる。既存設定・配置情報・実行ファイルと補助ファイルのhash一致、リンクのない既存ディレクトリ、Gitの追跡対象がないことを確認する。Gitの除外対象でない場合は、実効CodexHomeの正規管理blockにあるCLI登録と配置先が一致することも必要である。復元先は既存設定の値を保持し、配置外の復元先には通常の導入ガードを適用する。

更新状態ファイルがCLIの起動gateに拒否される状態のとき、導入は何も変えず停止する。インストーラーは状態ファイルもstageも移動・削除しない。状態ファイルのパス・product/schema/phase・実在する成果物のパスを示し、利用者が更新の停止を確かめたうえで導入先の外へ手で退避（削除しない）する手順を案内する。`switching`・`migrating`・`cleanup`の更新中は待たせ、リンク・多重リンク・代替データストリーム付き、ロックなどで読めない状態は案内せず停止する。手順は[トラブルシューティング](readme/troubleshooting.md#when-the-installer-reports-an-unusable-update-state-file)を参照する。

作業先・更新バックアップ・ソース・Codex内部へのガードは維持する。配置前と移行前にパス・設定・hashを再確認し、`-ExpectedCommitSha <40桁SHA>`を渡した場合は署名付きマニフェストが示す最新版のcommitとも照合する。共通guideの再登録では、検証済み配置のguideとUTF-8本文が一致するLF/CRLFの差だけを認識し、編集済み本文は拒否する。旧更新stageはこのモードで清掃しない。これらは非原子的な整合確認であり、ディレクトリ実体を固定する機構ではない。

通常はインストーラーが設定を作成します。手動の初期化は[初期設定](readme/initial-configuration.md)を参照してください。`backupDirectory`は保護された共通metadata基点で、レジストリ記録を`.registry-records-v1/<operationId>`へ保存します。新しいファイル・フォルダー削除は操作記録やsnapshotを作りません。

ファイル・フォルダーは通常Windowsのゴミ箱へ移し、復元はWindowsの画面で行います。末尾名がWindows予約名の通常ファイルは、実体と親・名前・属性を固定して照合し、追加確認やShell試行なしで永久削除します。予約名の祖先・ディレクトリ・reparse pointは対象外です。通常名の対象は、Windowsが対象をゴミ箱に対して大きすぎると判定し、元の実体を再確認できた場合は、元の名前の永久削除を試みます。削除の完了を確認できたときだけ`permanently_deleted`を返します。サイズ超過以外の失敗からは永久削除へ切り替えません。CLIの`restore`（`registry-restore`の別名）とMCPの`restore_registry`はレジストリ専用です。MCPは`delete_files`・`delete_registry`・`restore_registry`・`reconcile_registry`・`list_operations`の5ツールです。`operations`と`list_operations`にもファイル削除を載せません。

旧ファイルデータと旧レジストリ配置を扱うのは`migrate [--dry-run | --apply [--if-needed | --retry-legacy-discard]]`だけです。旧ファイルの復元互換は終了し、所有確認済みの旧退避rootと操作記録を本文の展開・hash・コピー・bundle化なしでWindowsゴミ箱へ破棄します。レジストリの完全保全と非上書き復元は維持します。インストーラーの`migrate --apply --if-needed`はpolicy 2評価済みの中央旧GUID走査を省き、更新時のonline owned store/restore rootの固定位置と小markerだけを確認します。通常削除・一覧・保守に旧ファイル走査を入れません。所有不明・registry signal・offline・拒否は警告して残し、file整理の未完了だけでregistry通常操作を止めません。中断gateは自動解除せず、元フォルダーとWindowsゴミ箱を確認後の`migrate --apply --retry-legacy-discard`だけで明示再評価します。設定検証は無走査・不変更の`validate-config`を使います。移行開始後の導入失敗では新exe・設定・登録を保持します。

## sandboxとゴミ箱へのアクセス

削除元への書込みが許可されても、ホストのsandbox内でWindowsゴミ箱への書込み権限を取得できるとは限りません。`delete --dry-run`はShell移動を行わないため、実処理の権限を保証しません。`COPYENGINE_E_ACCESS_DENIED_SRC`（`0x80270021`）だけから元対象のACL破損と判断せず、実行元のsandbox条件とゴミ箱へのアクセスも切り分けます。

対応するCodexの`exec_command`では、実削除を初回から`sandbox_permissions: "require_escalated"`で申請します。Windowsの管理者起動とは別の条件であり、Prunlet自身の自動昇格や承認ポリシーの無効化はありません。現在のホストが権限要求を提供しない、または禁止している場合は、実効設定と正式な承認経路に従います。拒否された対象を別shell・別APIへ付け替えません。

Windowsの管理者権限が必要な場合は、実削除前に実トークンと必要な権限を確認し、許可済みの範囲でエージェントが管理者CMDを起動します。`Start-Process -Verb RunAs -WindowStyle Hidden`等は起動制御にだけ使い、実削除はそのCMD内から配置済みPrunlet CLIと同じ設定で直接実行します。PowerShellツールの`EncodedCommand`本文では、hookは`Start-Process`（alias `start`・`saps`）を原則拒否し、次の固定形だけを許可リストで照合して通します。`-FilePath`（静的な`cmd`・`cmd.exe`・`C:\Windows\System32\cmd.exe`）と`-ArgumentList`（単一引用の文字列1つ）は名前付きで必須とし、引数文字列は`/d /c ""<hookを起動した配置済みCLI>" --config "<同じ設定>" <引数>[ > <出力先.json> 2>&1]"`に全体一致させます。CLI・設定・出力先・引数はASCIIの英数字と`_ . : \ = -`・空白だけで、cmd.exeの演算子・引用・展開に使われる文字は含められません。出力先は空白なしの絶対パスで拡張子`.json`に限ります。併用できる引数は`-Verb`・`-WindowStyle`・`-WorkingDirectory`と`-Wait`・`-PassThru`・`-NoNewWindow`です。位置引数・省略形・`-Name:value`形・重複・配列・二重引用・変数・ヒアストリング・バッククォート退避と、非ASCIIや空白を含むレジストリキー名は検査できないため拒否します。この経路は引数文字列をCMD規則で再解析しないため、cmd.exeの引用剥がしや区切りとの解釈差を持ちません。Codexやストアアプリが非管理者であることだけでは、管理者プロセスを起動できない根拠になりません。手動実行用スクリプトを渡す前に、管理者起動の成否、起動先の実トークンと必要なprivilege、CLIの終了コード・JSON・対象の状態まで確認します。本人の同意・認証が必要な場合や実際の起動失敗・正式な拒否では、その阻害理由と必要最小限の操作を伝えます。

失敗した削除の自動再送は行いません。削除前に止まった権限不足を確認し、利用者が管理者での再実行を明示許可した場合は、エージェントが上記の経路で実行します。ポリシー拒否と結果不明はこの対象に含めません。レジストリのnative sessionによる検証は、引き続き固定したPrepare入力・scope・実トークン・Run permitの契約に従います。

ファイル結果は`recycled`・`permanently_deleted`・`would_recycle`・`would_permanently_delete`・`already_absent`・`failed`・`ambiguous`です。`permanently_deleted`の元の名前はゴミ箱から復元できません。dry-runは予約名の通常ファイルを`would_permanently_delete`で示し、不変更を保ちます。それ以外はWindowsの最終判定を行わず、サイズ超過や対象ボリュームの即時削除設定によって永久削除になる可能性を警告します。`failed`・`ambiguous`は成功扱いにしません。Shell直前に対象名が差し替わると別実体がゴミ箱へ移る可能性があり、移動後の実体が一致しない場合は`ambiguous`で停止します。`ambiguous`となった削除は、許可取得だけを根拠に再送せず、CLIのJSON・元対象・Windowsのゴミ箱を確認します。ファイルの操作ID・Prunlet復元記録による照合は提供しません。レジストリ切断後は操作IDを使う`registry-reconcile`で照合し、同じ削除を再送しません。

退避先の保護では、設定された各ボリュームの保存先も実体とボリュームの対応を確認します。別ボリュームの設定先でも、権限不足や不正なリンクなどで確認できない場合は、対象外の保存先を誤って削除しないよう削除とdry-runを停止し、該当する設定パスと理由を返します。

## 使用中のファイルと同時実行

再帰永久削除では、列挙した子のFile ID・属性を実体のハンドルと照合し、そのハンドルから取得した時刻を変更検知の基準にします。NTFSのハードリンクでは列挙情報に古い時刻が残るため、列挙時刻だけの差を変更とは判定しません。照合失敗時は、失敗した子の絶対パスと、列挙・捕捉時の基準・実測の識別情報と時刻を`error`へ返します。

共通排他が必要な操作は`maintenance.lock`が解放されるまで待ち、取得後に続行します。この固定ロックは操作記録ではなく、競合解消のために削除しません。60秒を超える待機でも、時間だけを理由に失敗せず、待機中は元対象と復元データを保全します。保持プロセスが終了するとOSがロックを解放します。

1秒以上の待機はstderrへ経過時間を出し、以後5秒おきと取得時に通知します。CLIのstdoutは最終JSON専用です。MCPの`tools/call`に`params._meta.progressToken`を指定すると`notifications/progress`で受け取れます。最終応答後は通知を送りません。

独立したファイル対象はprocess共通のworker上限内で処理します。同一対象・親子の競合と、同じ要求内で共有するハードリンクの固定削除は排他します。別の要求やprocessに含まれる別名は、この要求内のFile ID排他の対象ではありません。MCP要求の並行数とfile worker数を区別し、registry privilege変更をfile workerと並行させません。

使用中のDLLやファイルはWindowsが移動を拒否する場合があります。Prunletはコピー・属性やACLの変更・利用プロセスの終了で拒否を回避しません。失敗や不明状態は元対象とゴミ箱を確認してください。

ファイル削除の失敗はCLI/MCPの`error`に対象パス・HRESULT・取得できたWin32エラー番号を含めます。Win32エラーから導出するHRESULTはその由来も明記し、APIが返したHRESULTと区別します。共有・ロック違反と削除元へのアクセス拒否では、通常ファイルのRestart Manager照会とプロセスのロード済みモジュール照会で、観測できた保持元のPID・名前・ファイルパスも返します。read-onlyのロード中DLLもアクセス拒否になる場合がありますが、拒否そのものは保持元や原因の証拠ではありません。診断は失敗後の現在値であり、権限不足・プロセス終了・時間や件数の上限により全保持元を特定できるとは限りません。ディレクトリ配下のファイルハンドルは列挙せず、リンク先も走査しません。特定できない場合はその旨を返し、診断によって削除状態の変更・自動再試行・プロセス停止は行いません。

永久削除の要求が受理された後、削除用ハンドルを解放しても名前の状態を確認できなかった場合は、確認できなかった項目と到達段階を`error`に示し、`ambiguous`で停止します。Win32エラー5はアクセス権の制限だけでなく、別のハンドルが残っていて削除待ちの場合にも返るため、番号だけでは原因を断定できません。削除の完了や復元可能性を推測せず、元の場所とWindowsのゴミ箱を確認してください。

Cargoのビルド出力と一時領域は指定した外部ビルド領域へ隔離します。用途を終えた領域の保持・清掃は[検証手順](verification.md#検証後の保持と清掃)に従います。

## 明示的な削除待機キュー

通常の`delete`は共有違反を自動再送しません。使用中の対象を削除前に待機させる場合だけ、`delete-queue [--recursive] -- <絶対パス> [...]`または`delete-queue [--recursive] --paths-file <絶対JSONパス>`へ明示的に登録します。CLIのshell・設定・権限の境界は通常の削除と同じです。拒否された削除や`ambiguous`の再試行先には使いません。

登録応答で受け取ったジョブIDを`delete-queue-status <job-id>`へ渡して状態を確認し、待機を取り消す場合は`delete-queue-cancel <job-id>`を使います。登録成功だけで削除完了とは判定しません。取消は`pending`の間だけ受理し、削除開始後は取り消せません。

応答は`jobId`・`status`・`result`・`error`・`waitReason`・`workerProcessId`・`maxWaitSeconds`・`retentionSeconds`・`expiresUtc`です。`status`は`pending`（待機中）・`running`（削除の準備・実行中）・`completed`・`failed`・`ambiguous`・`cancelled`・`unavailable`です。共有違反を検知した後の`pending`では、`waitReason`に待機理由と対象を返します。受付直後は検査前のため空の場合があります。削除結果がある場合は`result`内の通常の`FileDeleteResult`を確認し、`failed`・`ambiguous`を成功扱いしません。照会不能・終了・保持期限切れは`unavailable`となり、結果不明として再送を止めます。

MCPは5ツールを維持し、既存の`delete_files`に`action: "enqueue"`で登録、`action: "status"`または`"cancel"`と`jobId`で照会・取消を行います。通常の同期削除は従来の入力で利用できます。

同じexeからジョブ専用の一時workerを起動し、ユーザー限定IPCで要求を受け、ジョブと照合情報をメモリーだけに保持します。同じユーザーSID・Windowsセッションで最大8 worker（完了後の保持中を含む）です。1要求1〜256パス（同期`delete`の1024件とは別の上限）、親を含む実体照合対象は全体で最大4096項目、IPC入力は最大1 MiBです。対象・親・再帰対象の子の実体を削除前に確認し、事前検査の共有・ロック違反（Win32 32/33）だけを1秒間隔で待機します。待機期限はなく、`maxWaitSeconds`は`null`です。待機中に対象が差し替えられたり再帰範囲が変わったりした場合は中止します。削除開始後の失敗や不明な結果からは再送しません。

最終状態の`completed`・`failed`・`ambiguous`・`cancelled`は1時間保持し、`retentionSeconds`は3600、保持期限を`expiresUtc`で返します。受付済みジョブは呼出元の標準入出力が切れても継続します。初期の受付応答を確認できない場合も、呼出元から同じ削除を再送しないでください。

ジョブIDはファイルの操作記録・復元用IDではなく、`operations`や`list_operations`へ載りません。OSやworkerの消失、通信切断によって結果が分からない場合も自動再送せず、元対象とWindowsのゴミ箱を確認します。ディスクへのキュー保存や再起動後の再開は行いません。

## 登録

```powershell
$bin = Join-Path $env:USERPROFILE '.local\Prunlet\bin'
$rollback = Join-Path $env:LOCALAPPDATA 'Prunlet\Backups\integration-backup'
& (Join-Path $bin 'install-codex.ps1') `
  -ExecutablePath (Join-Path $bin 'prunlet.exe') `
  -ConfigPath (Join-Path $env:USERPROFILE '.local\Prunlet\config.json') `
  -BackupDirectory $rollback
```

既定の登録先は`CODEX_HOME`、未指定なら`%USERPROFILE%\.codex`です。`-CodexHome <絶対パス>`で隔離した設定先も指定できます。`hooks.json`の既存entryは保持し、Prunletのhandlerだけを追加します。`config.toml`には`[mcp_servers.prunlet]`と必要な`features.hooks = true`を追記します。既存の同名MCP、異なるPrunlet登録、明示的な`features.hooks = false`があれば書込み前に停止します。

設定ファイルの上書き前に、`-BackupDirectory`へ元ファイルと復元記録を保存します。この保存先はCodexHome、ユーザーの`.codex`、リポジトリの外に置いてください。Prunletの削除バックアップとは別の用途です。変更対象の`features`と`mcp_servers`にquoted key、表名の内部空白、dotted root keyがある場合や、複数行文字列を含むTOMLは、既存値を保持するため自動更新を拒否します。その場合は手動登録が必要です。プロジェクトのtrust tableなど、変更対象以外のquoted tableは保持します。設定ファイルの更新中にI/Oエラーが起きた場合は、表示された保存先の復元記録を確認してください。

フックの登録後はCodexで`/hooks`を開き、Prunlet hookの定義を確認して信頼してください。`install-codex.ps1`はhookのtrust記録やAGENTS.mdを変更しません。共通AGENTSを変更するのは上記の明示オプションです。Codexを再起動してMCP・共通指示・hookの読込みを確認します。

MCP登録の実行内容は次のとおりです。

```powershell
& $exe --config $config mcp
```

## hookの検査範囲

対応するtool名は`Bash`、`exec_command`、`functions.exec_command`です。入力は`tool_input.command`または`tool_input.cmd`を読みます。対象外toolや削除候補のないshell入力にはexe単体で`{}`を返します。認識した直接ファイル削除は理由とPrunlet CLI手順を付けて拒否し、入力の自動置換を行いません。

`exec_command`系で`tool_input.shell`が`pwsh`・`powershell`・`cmd`（`.exe`や絶対パスを含む）と明示された場合は、その文字列規則を使います。`Bash`への追加property、shell未指定・未知・`bash`等の指定だけでは実行器を推測せず、複数の規則で安全側に検査します。Windowsのホストには未知shellをCMDで実行するものがあるためです。

cmd.exeに文字列を読み直させる入り口は許可制で、単純な形だけを通します（配置済みのPrunlet CLIにも特別な通過規則はありません）。入れ子の本文は、引用の内外を問わず`&`・`|`を含む形（`2>&1`は通ります）と、`"`が奇数個の形を、削除と無関係でも拒否します。対象は、`cmd /c`・`/k`・`/r`の本文、Git Bashやpwshが組み立てるcmd.exeのコマンド行、`for /f`のコマンド集合（`'…'`・`` `…` ``）、`.bat`・`.cmd`の直接実行、PowerShellの`Start-Process cmd`、`forfiles /c`、本文switchのない`cmd`（`echo ver | cmd`・`cmd < x.txt`）です。単純な形は、`^`・`%`・`!`・改行を含まず、引用の外に`( ) ; { } | &`を含まない本文です（`2>&1`は通ります）。それ以外は、削除と無関係でも拒否されます。最上位のCMD入力とshell未指定の入力は、`del.`・`rd[`のような名前の直結、`^`・CR・U+180Eの混入、`%COMSPEC% /c del x`のような動的な実行名、`start`の許可リストなど、字句の規則で検査します。

次のように書き換えてください。

- Windowsの操作はPowerShell（PowerShellツール、または`exec_command`の`shell=pwsh`）で直接書き、`cmd /c`を経由しません。`cmd //c "cd /d C:\x && dir"`や`cmd /c "echo %PATH%"`のように`&&`・`|`・`%`を含む本文は拒否されます。
- Prunlet CLIはcmdを経由せず、PowerShellから`& '<prunlet.exe>' --config '<config>' delete --paths-file <json>`と直接起動します。導入先のパスに`( ) ; { } &`・`"`があると（空白だけでは拒否されません）、cmdを経由した呼び出し（`cmd.exe //d //c "<prunlet.exe> --config <config> delete …"`など）は拒否されます。その場合は、PowerShellから直接起動してください。
- `for /f`のコマンド集合（`'…'`）は、ファイルの中身を読む`for /f %i in (list.txt) do …`か、PowerShellの`ForEach-Object`に書き換えます。入力のどこかに`for`と`/f`（英数字・`_`・`.`・`-`の直後でないもの。引用を含む語では位置を問わない）と`'`か`` ` ``がそろうと、`for /f`でなくても拒否されます（`echo for & echo /f it's`・`echo "for" & dir /f & echo 'a'`など）。`Start-Process cmd\`のように末尾の`\`・`/`・`.`・空白を落とすと`cmd`・`.bat`になる起動先も拒否します。Git Bashの`start "" "https://x/?a=1&b=2"`のように`&`などを含む値を`start`へ渡す形は拒否されるため、PowerShellの`Start-Process`（`cmd`・`.bat`以外）で開きます。`.bat`は、引数に`% ! ^ & |`などを含めない形で起動します。
- `set X=1 & echo %X%`のように同じ行で`set`と参照を書く形は通ります。実行名の位置の`%X%`（`call %COMSPEC% …`）は拒否されます。
- Git Bashの`start //b x`は`//b`の読みを確定できないため拒否します。`cmd //c "start /b x"`と書いてください。

規則と例、許容する誤拒否の一覧は[フックのCMD規則](agents/hook-cmd-rules.md)にあります。

`cmd`のwrapperは、Git Bash向けに`/`を重ねた`//d //c`、`/C`と同じ意味の`/R`、`/d/c`のような連結、`/cdel`のような直結本文も本文として検査します。本文switchより前の未知のswitchや引数、5段以上の静的wrapperの入れ子は、検査できないため拒否します。CMD規則では括弧なしの`for ... do <command>`・`... else <command>`の後続を、PowerShell規則では代入の右辺、`return`等の式、dot呼出し（`. <command>`）の後続をコマンドとして検査します。CMD規則では、cmd.exeが実行名を最初の`/` `,` `;` `=`で打ち切ることに合わせ、`rd/s`・`del,x`・`call,del`・`do,del`・`else=del`や、`if exist x,del y`のように`if`の条件へ引用外の`,`で直結した実行名も検査します。`=`での打切りはshellがcmdと明示された場合（`cmd /c`等の本文を含む）に限り、shell不明時は`rm=1`のようなPOSIX代入と区別するため、`=`の直後が`/`の形（`rd=/s`）だけを対象にします。実行名の位置のリダイレクトや`@`・`,`だけの語、`call`の連続（`call >nul del x`・`do >nul del %i`・`@ del x`・`call call del x`）、`start`が起動する内部コマンドとwrapper（`start "" /b del x`・`start cmd /c del x`）、`for /f`のコマンド集合（`('del x')`・usebackqの`` (`del x`) ``）、本文が`"`で始まる`cmd /c "del x" y`（cmd.exeは最初と最後の`"`を外して実行します）も検査します。ただしCMD規則の`start`は、子の`cmd /K`が`^`・`%`・`, ; =`などを読み直すため、単純な形だけを解析します。`start`から引用の外にある次の`&`・`|`・改行までを元の文字列から取り直し（フック独自の文境界`; ( ) { }`では切りません）、その文の引用の外に`^ % ! , ; = ( ) { } < >`があるもの、`start,`・`start;`のような直結、未知のswitch、引用が語の途中にあるタイトル・実行名（`"t"cmd`）、実行名より前の語（switch・switchの値・タイトル）にある引用の外の語頭以外の`/`（cmd.exeは語の途中の`/`でも区切るため、`start /dX/d Y del z`・`start /min/d`・`/D C:/w`。`\`で区切るか`/D "C:/w"`と引用すれば通ります）、値を取るswitchの値の語が`/`で始まる形（`start /D /D . del x`。cmd.exeは次のswitchとして読みます）、`start`の文の単独のCR（直後がLFでない`\r`）は検査不能として拒否します。実行名が`"`で始まる場合は、子の`cmd /K`が最初と最後の`"`を外して実行するため、外した形でも検査して検知すれば拒否します（`start "" "echo" a" & del "y`）。拒否の例は次のとおりです（`start ; /b del x`・`start , /b del x`・`start echo a ; A^&del y`）。引用の中の`, ; = ( )`は許し（`start "My App (x86)" "C:\Program Files (x86)\a.exe"`）、`%`・`!`・`^`は引用の中でも拒否します。URLに`=`を含む場合は引用してください（`start "" "https://example.com/?a=1"`）。引用文字列・ヒアストリング内のdataは従来どおり通過します。正規のPrunlet CLI呼出し（`cmd.exe /d /c "<prunlet.exe> --config <config> delete --paths-file <json>"`、Git Bashからの`//d //c`形、`call`付き）に特別な通過規則はなく、ほかの入れ子の本文と同じく、読み直される本文を検査して通します。入れ子の本文は、引用の内外を問わず`&`か`|`を含む（`2>&1`の形は除く）、または`"`の数が奇数のとき拒否します（粗い規則）。導入先のパスに`( ) ; { } &`・`"`があると（空白だけでは拒否されません）、cmdを経由した呼び出しは拒否されるため、PowerShellから直接起動してください。

Codexの`exec_command`はフックへ`Bash`とコマンド文字列を渡し、実行shellを渡しません。`shell: "pwsh"`だけではPowerShellと別shellを区別できないため、そのままのヒアストリングは安全側に拒否されることがあります。SSHの存在や接続先の名前を使った削除の素通し例外は設けません。

Mac等へ送るシェルスクリプトを単引用ヒアストリングに入れた**ローカルPowerShellスクリプト全体**は、shellを起動せずにUTF-16LE Base64へ変換し、単独の`pwsh -NoProfile -EncodedCommand <base64>`として渡します。たとえばCodexのJavaScript実行環境では次の形です。`script`は実際に使うローカルPowerShellスクリプトへ置き換えます。

```javascript
const script = "# Prunlet\n" + "$remote = @'\nprintf 'hello from Mac\\n'\n'@\n& 'C:\\Program Files\\Git\\usr\\bin\\ssh.exe' mac $remote";
const bytes = new Uint8Array(script.length * 2);
for (let i = 0; i < script.length; i++) {
  const unit = script.charCodeAt(i);
  bytes[i * 2] = unit & 255;
  bytes[i * 2 + 1] = unit >>> 8;
}
const encoded = bytes.toBase64();
const result = await tools.exec_command({ cmd: `pwsh -NoProfile -EncodedCommand ${encoded}`, shell: "pwsh", login: false });
text(result.output);
```

先頭のASCIIコメントはGit Bashによる先頭スラッシュのパス変換を避けます。Base64は暗号化ではないため、秘密をコマンドやログへ埋め込まないでください。フックはこの単独・無引用の形式だけを厳密に復号し、PowerShellの文字列とローカルの直接削除を検査します。認識した省略形やwrapper、動的な引数、追加コマンド、不正なBase64・UTF-16は拒否します。復号本文では、`& 'C:\Program Files\Git\usr\bin\ssh.exe'`のような完全な単引用リテラルの実行名も検査します。同じ構文でのローカル削除、`reg`、別shellや`Start-Process`の呼び出しは拒否します。引用した`reg`は動的な動詞やネイティブ引数の解釈を保証できないため、照会も含めて従来どおり拒否します。SSHへの単引用文字列・単引用ヒアストリングの引数はデータとして扱い、その前後のローカルコマンドは引き続き検査します。未対応構文（展開文字列の`$()`、ブロックコメント、ハッシュ表、スマート引用符、Unicode escape、変数・式・部分引用を使う動的な実行名、末尾に空白やドットのある実行名など）は安全側に拒否します。shell不明の元コマンドをSSH名だけで許可する例外はありません。検出を保証しない範囲は[検出保証の範囲外](#検出保証の範囲外)にまとめています。

登録するWindows hookコマンドは`<Systemのcmd.exe絶対パス> /d /c call "<prunlet-hook.exe>" --config "<config>" hook --cli-executable "<prunlet.exe>"`です。`prunlet-hook.exe`は`prunlet.exe`と同じexeを同じフォルダーへ別名で配置した入口で、ファイル名によりhook入口として動作し、この5引数の形（configと`--cli-executable`はどちらも絶対パス）だけを受理して、それ以外は理由付きで拒否します。`--cli-executable`の値は拒否時に案内するCLIの実行パスです。Codexは環境の既定シェルをフックへ引き継ぐため、CMDを明示して`call`をCMD内で実行します。登録パスにCMD再展開文字やPowerShellの展開文字（ドル記号・バッククォート）が含まれる場合は、書込み前に自動登録を拒否します。旧`--hook-script <script>`は互換引数として受理するだけで、PowerShell backendを起動しません。更新で配置済み旧backendを退役させる際は、製品バックアップを保全してCoreによるWindowsゴミ箱への削除を使います。

| 入力 | 結果 |
| --- | --- |
| 認識した`Remove-Item`・削除alias・CMDの`del` / `erase`によるファイル削除 | 拒否してCLI手順を案内 |
| レジストリを含む`Remove-Item`・既定alias、`Remove-ItemProperty`・`rp` | 拒否して専用CLIを案内 |
| `reg delete`・`reg.exe delete` | 拒否して専用CLIを案内 |
| 読み取れるwrapper内のファイル削除・レジストリとファイルの混在 | 拒否。各文を個別に検査する |
| 削除候補のない入力、Prunlet CLI自身 | 通過 |
| 未知のshell | 自動置換しない。検出可能な直接削除は拒否 |
| 不正なhook JSON、入力検査の失敗 | 理由を付けて拒否 |

フックはstdoutにJSONだけを返し、診断はstderrへ出します。Codexの既存の承認・安全設定・他hookの判定を変更しません。

レジストリ限定の素通し例外はありません。認識した`Remove-Item`・既定alias、`Remove-ItemProperty`・`rp`と`reg[.exe] delete`を拒否します。`reg query`や`echo`の引数にある無関係なコマンド文字列は通過します。既存のwrapper・escape検出を維持します。`{}`は実行許可ではなく、他hookとホストの承認へ判断を委ねる応答です。

拒否理由には、検知した命令・オプションと判定時のshell解釈を含めます。shell情報がない・未対応の場合は候補としての解釈であり、ローカル削除と確定したものではないと説明します。検索文字列やリモートスクリプトの引用が別shellで命令と解釈される可能性を区別し、Windows用CLIの案内をリモート削除へ適用しません。検査不能な構文や入力は、その原因を返します。

削除命令を検知していない拒否（構文を静的に検査できない場合）は、原因と書き換えの方向、ファイル削除用CLIの1行だけを返し、削除の詳しい案内は付けません。拒否のたびにエージェントの文脈を大きく消費しないためです。削除命令を検知した拒否は、従来どおり次の案内を付けます。

削除と無関係な定型の構文は検査不能として扱いません。POSIX規則では、終端語を引用したヒアドキュメント（`<<'EOF'`・`<<"EOF"`・`<<\EOF`）の本文を、受け取る文が`cat`で標準出力を`/dev`・`/proc`以外の静的なパスへ書き出す形か、`tee`（`-a`・`-i`・`-p`・`--append`・`--ignore-interrupts`・`--`だけを静的なoptionとして取り、書き出し先は静的なパスだけ。標準出力（fdが空か`1`）もファイルか`/dev/null`へ向けた形だけ）か、`python`・`python3`・`py`・`node`にoptionだけを付けた形のときに限り、コマンドではなくdataとして読み飛ばします（インタプリタの本文は`-c`と同じく検査対象外）。パイプ・同じ行の後続文・出力先が変数・コマンド置換・逆引用符・グロブなどの動的な語の`cat`・`tee`・`/dev`・`/proc`の別表記（`//dev/stdout`・`/./dev/stdout`）や`..`を含む出力先・標準出力でないfd（`3>`等）への出力・`(`/`{`の中・`$(`や逆引用の中（新しい読みでは前の行から開いたままの逆引用を含む）・算術や`[[`の中・shellやssh・終端語を引用しない本文、終端語が英数字・`_`・`-`・`.`以外を含むか引用の中に退避・`$`を含む本文（`<<'EOF '`・`<<"E\"F"`・`<<$'EOF'`）は、従来どおり本文を文として検査します。本文の終わりはbashと同じく終端語と行全体が一致した行とします（`<<-`は先頭のタブだけを除きます。見出しの終端語の直後が`\r\n`のCRLFの入力では、終端行も`EOF\r`と完全一致させます）。字下げした終端語の行は本文の一部です。文として検査する本文と終端行はそれぞれ独立に読み、本文中の引用（`Don't`など）を終端の後ろへ持ち越しません。終端語を確定できないヒアドキュメント（退避を含む`$'…'`など）と、閉じない`"$(`は検査できないため拒否します。`"$(…)"`の中のヒアストリング（`count="$(wc -l <<< "$lines")"`）と、語頭の`#`から行末までのコメント（中の`'`・`)`を含む）は、閉じの判定に数えません。算術（`$((1<<2))`）や同じ行の逆引用の中の`<<`はヒアドキュメントとして扱いません。字句の読み分けで削除を見逃さないよう、POSIX規則と非strictのPowerShell規則は従来の読みでも検査し、どちらかで検知すれば拒否します（[設計](../DESIGN.md#フックのshell解析境界)）。終端語を引用しない本文（`<<EOF`）は、bashと同じく`$(…)`・逆引用の外の`'`・`"`を引用とせず`#`もコメントとしない読みでも検査します（`Don't $(unlink x)`は拒否されます）。制御構文の中の代入（`do n=$(basename $f)`）、`[`・`[[`、終端語の後ろのリダイレクトだけ（`done 2>&1`・`done < list`）も検査します。代入には`a+=1`・`a[0]=1`も含め、prefix・代入の後ろがリダイレクトだけの形（`exec 3>&-`・`exec >log 2>&1`・`FOO=1 >out`）は通します。リダイレクトとして読み飛ばすのは引用外・非退避の`<`・`>`で始まる語だけで、退避・引用した`\>`・`'>'`・`2">"x`はoptionの値などの通常の語として、`>-`は`-`という名前のファイルへのリダイレクト1語として読みます（`env -u \> unlink x`・`env >- unlink x`は拒否されます）。実行名の位置のブレース展開（`r{m,} x`・`{unlink,x}`）は、bashが展開後に実行名を決めるため検査できず拒否します。文として検査するヒアドキュメント本文の中（本文のJSON行`{"a":1,"b":2}`など）は、`{`・`}`を区切りとして読み、ブレース展開として拒否しません。引数の位置のブレース展開（`mkdir -p x/{a,b}`）は通します。PowerShellの`EncodedCommand`本文では、二重引用内の`$(...)`のうち変数・プロパティ参照・数値添字だけの形（`$($sw.Elapsed.TotalSeconds)`）と、静的な`.ps1`を`-File`で実行するpwsh（`-NoProfile`・`-NonInteractive`・`-NoLogo`・`-ExecutionPolicy <値>`のみ併用可）を通します。メソッド呼出し・コマンド・変数のパス・`-File -`は従来どおり拒否します。Windowsで`Bash`のshellが不明な場合は、POSIX規則でdataと読める本文も、CMD・PowerShellの候補解釈で従来どおり全文を検査します（本文の行頭の`rm`・`del`等は拒否されます。PowerShellは`python --% <<'EOF'`や引用の読み分けで`<<`を構文エラーにしないため、本文を除外しません）。

拒否時は配置済みexe・設定で、ファイルには`delete --paths-file <absolute-json-file>`、レジストリには`registry-delete --view <32|64> [--value-name <literal-name> | --value-name=] [--recursive] -- <single-key-path>`を最初からCMDで使う手順を案内します。レジストリで成功した`operationId`を保持し、`registry-restore <operationId>`（`restore`もレジストリ専用の別名）で非上書き復元します。ファイル・フォルダーは操作IDを保存せず、`recycled`の項目だけをWindowsのゴミ箱で復元できます。MCP代替入口は`delete_registry`・`restore_registry`です。view必須、既定値の空文字、完全ACLの権限とKTMの境界は[レジストリの削除と復元](readme/registry-deletion.md)を参照してください。削除許可とホスト承認を維持し、拒否対象を別経路で再試行しません。hook自身は削除・自動置換・PowerShell backend起動を行いません。

MCPの1行とhookの入力全体は、UTF-16の文字数で1,048,576文字まで受理します。MCPは空白だけの行を従来どおり無視します。それ以外の超過行は残りを改行まで読み捨ててエラーを返し、次の要求を処理します。不正なUTF-8を含む行も改行まで読み捨て、`id`を`null`にしたJSON-RPCのparse error（-32700）で拒否して次の要求を処理します（stdinの読取りそのものの失敗では従来どおり終了します）。hookは上限超過を検出するとEOFを待たず拒否します。読み取り中も保持する入力をこの上限までに抑えます。

### 検出保証の範囲外

このhookは任意コードの全削除を検出する境界ではありません。動的なコマンド名、独自alias、.NETのファイルAPI、他言語のコード、外部スクリプト、対話型shellへ後から送る入力、入力の外で定義された環境変数の値、`for /f`が読むファイルの中身などは検出対象外です。PowerShellの`Start-Process`と`start`（`Start-Process`のalias）は、起動先が`cmd`・`.bat`・`.cmd`のときだけ拒否し、それ以外の起動先と引数は検出対象外です。cmd.exeが文字列を読み直す入り口のうち、次のものも検出を保証しません。

- cmd.exeを起動する別の道具: `schtasks /tr`、`runas`、`wmic process call create`、`psexec`、`conhost`、`wt`、`xargs`・`find -exec`・Git Bashの`timeout 5 cmd //c …`や`winpty cmd //c …`のような前置き、PowerShellの`[Diagnostics.Process]::Start('cmd','/c …')`のような.NETの起動API（基準でも`rm`などを通している既存の限界です）。
- 拡張子のない名前が`.cmd`・`.bat`に解決される起動。
- Bashツールの入力での`if=`・`for=`・`call=`・`else=`の直結形（`if=1==1 del x`・`call=^^^del x`）。bashでは代入になり、`del`はGit Bashのコマンドではありません。Bashツール以外でshellがない入力は、cmd.exeの読みと区別できないため`if=`・`for=`・`call=`を拒否します。
- shell=cmdの最上位での`if=`・`for=`・`call=`の直結形（`@for=^^^del x`・`call=1==1 del x`）。cmd.exeが`=`を区切りとして読む形で、後ろが実行にならない構文も含みます。最上位の入力は字句規則だけで検査します。
- 実行名や`if`の直後に`^`を置いて語を作り替える形（`^^^del x`・`if^1==1 del x`・`if 1==1^del x`）。cmd.exeは`^del`のような別の名前として読むため実行されない形が大半ですが、すべてを再現して確かめる規則は置きません。
- 最上位のCLI呼び出しで、引用の中に`&`を入れて、cmd.exeの引用の読みとのずれを突く形（引用の開閉がずれると、引用の外にあるはずの`&`以降が実行されます）。最上位の入力は字句規則だけで検査し、入れ子のcmdのような粗い規則は当てません。
- 最上位の`if`の区切り形のうち、`^`で退避した`;`・`,`を条件と実行名の間に置く形（`if 1==1^;del x`・`if 1==1^,del x`）と、shell未指定・Bashツールの`if 1==2 (echo) else=del x`。条件の範囲（`exist`・`defined`・`errorlevel`は2語、`==`は直結形か分かれた形、`equ`などは3語）に、`==`を除いた後も引用の外の`=`が残る形（`if 1==1=del x`・`if 1 equ 1=del x`・`if exist a=del x`）は拒否します。
- `.bat`・`.cmd`の中身。引数だけを検査し、ファイルの内容は読みません。
- 入力の外で定義された環境変数。`%名前%`が展開される値は、同じ入力の中で定義されたものだけを扱います。
- `cmd /c`以外の方法で複数行を順に実行するホスト。`cmd /c`は最初の改行より後ろを実行しないことを前提にしています。
- `!CMDCMDLINE`（遅延展開の形）。`%CMDCMDLINE`だけを拒否します。

エンコード済みコマンドは、単独の`pwsh -NoProfile -EncodedCommand <base64>`だけを復号して検査し、それ以外の形（省略形のoption、wrapper内、追加コマンドとの併用、引用・動的な値など）で認識したものは検査できないため拒否します。Prunletのローカル絶対パス検査・復元データ保存先の保護はCLIとMCPの入口で別途適用されます。通常の削除例とJSON一覧の制限は[ファイルの削除と復元](readme/file-deletion.md#windows)を参照してください。

## 保護されたレジストリへの明示アクセス

通常の権限確認を使う`normal`が既定です。バックアップ／復元権限で扱う必要があり、対象の単独削除を明示的に許可されている場合だけ、CLIの`registry-delete`・`registry-restore`（別名`restore`）へ`--access-mode backupRestore`を指定します。MCPでは`delete_registry`・`restore_registry`の`accessMode: "backupRestore"`です。復元時にも指定が必要で、以前の削除方式やアクセス拒否から自動選択しません。

```text
<installed-exe> --config <absolute-config> registry-delete --access-mode backupRestore --view 64 --value-name <literal-name> --dry-run -- <single-key-path>
<installed-exe> --config <absolute-config> registry-restore --access-mode backupRestore <operation-id>
```

このモードは**64bit Windowsの64bitプロセス・view 64だけ**に対応します。バックアップ／復元オプションは要求access maskを無視し、通常の32bit view指定が効かないことを隔離検証で確認したためです。view 32の要求と32bitプロセスでは変更前に停止し、WOW6432Nodeへのパス付け替えは行いません。`normal`では従来どおり両viewを指定できます。Windowsの[既定viewの仕様](https://learn.microsoft.com/en-us/windows/win32/winprog64/accessing-an-alternate-registry-view)に従って64bitの既定viewだけを使います。

実効呼出し元に`SeBackupPrivilege`と`SeRestorePrivilege`が存在することが必要です。キー全体の完全ACL退避には従来どおり`SeSecurityPrivilege`も必要です。呼出し中だけ有効化して元に戻し、別ユーザーやSYSTEMの権限を借りません。native sessionでもクライアントの実効トークンを使います。ACL・所有権の変更、自動昇格、非トランザクション削除への切替は行いません。Windowsの既存キー用API [`ZwOpenKeyTransactedEx`](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-zwopenkeytransactedex) のバックアップ／復元オプションを使い、別パスへ付け替える方法ではありません。

同じ論理パス・viewの実体固定、通常リンクの拒否、完全退避、トランザクション、復元先の非上書き確認は維持します。権限を備えた読み取りが成功するだけでは、削除・復元可能と判定しません。まず同じ方式のdry-runで権限・接続を確認してください。実BAM等の保護キーがすべて操作可能になる保証や、Windows管理情報を意味的に清掃できる保証はありません。

## Windows管理データの清掃範囲

Prunletのレジストリ削除は、指定したキー・値を完全退避してトランザクションで削除する操作です。アンインストールやWindowsの管理データの整合修復を代行しません。AppContainer・Appx管理情報や共有バイナリ値は、製品名が含まれるだけでは削除可能と判断しないでください。汎用APIはこれらの意味を判別して自動拒否するものではありません。

AppContainerの正規API [`DeleteAppContainerProfile`](https://learn.microsoft.com/en-us/windows/win32/api/userenv/nf-userenv-deleteappcontainerprofile) は現在のユーザーのprofileを削除しますが、失敗時は状態が不定になり得ます。完全な退避・原子的な復元をPrunletの契約で保証できないため、このAPIへの自動切替や専用の削除コマンドは提供しません。StateRepository・AppxAllUserStore・CloudStore・AppCompatCache・BagMRU等も、対象レコードの形式・版・参照関係を検証する専用処理は未対応です。安全な単独削除の根拠が得られないデータは保持してください。

## レジストリの6801と起動コンテキスト

`Win32 6801`（`ERROR_RM_NOT_ACTIVE`）は、その実行コンテキストでレジストリのtransaction resource managerを利用できないことを示します。MSIX等から継承した仮想viewでも発生し得るため、番号だけでhiveの破損と判断しません。仮想view内のtransactionが利用できない場合は停止し、非transaction削除へfallbackしません。通常Windowsのレジストリを操作する場合は、以下の明示セッションを最初から選びます。

`registry-delete --dry-run`とMCPの`delete_registry`の`dryRun`も、実削除と同じ原本キー・権限・再帰範囲でtransactionへの接続を確認します。値やキーの削除をstageせず、書込み・commitは行いません。接続できない場合は`would_delete`を返さず失敗します。dry-run後の外部変更や、その後の実削除の成功までは保証しません。

切分けは次の読取りだけで行います。

1. 失敗した起動元・親process列・SID・hive・32/64 view・対象の正確な名前とnative pathを記録します。predefined hive handle、`APPMODEL_ERROR_NO_PACKAGE`、`TokenIsAppSilo=false`やtokenのvirtualization無効だけでは継承viewを区別できません。
2. 同じ起動コンテキストで対象の存在と識別情報を読み、transactional openのnative errorとrollback結果を記録します。読取りprobeには削除・修復を含めません。
3. 承認済みの独立した起動コンテキストがある場合は、同じSID・hive・view・正確な対象名で読取りを比較します。同じ文字列が別のキーを指したり不存在になったりするため、別コンテキストでの不存在を元対象の清掃成功と扱いません。識別が一致しなければ対象を同定できるまで停止します。

この切分けのためにOSのRMをresetしたり、ホストのpolicyをoverrideしたり、自動のTask Scheduler brokerを追加したりしません。起動フラグの変更でも解消しない場合があり、具体的な観測と検証範囲は[検証手順](verification.md#レジストリの削除と復元)に記録します。

## 通常Windowsのレジストリを明示して操作する

この方式は、通常Windows側のレジストリへの操作を明示して委任するためのものです。呼出元のjob・siloの制約をセッションへ引き継ぐ方式ではありません。通常デスクトップから同じexeを起動し、CLI・MCPと同じ専用設定を使います。検証用セッションは後述の固定入力による起動を使えます。サービスやタスクは登録しません。

設定へ次の2項目を追加します。`registrySessionFile`は、通常のローカルディレクトリ内の未使用の絶対パスを指定します。セッションの接続情報は本人とSYSTEMだけが読めるACLで作成するため、内容を共有・ログ出力しないでください。期限後も接続情報は残り、同じファイルを上書きしません。次の起動には別の未使用パスを設定するか、終了を確認してからPrunletで古い接続情報を明示清掃します。

```json
{
  "schema": 1,
  "backupDirectory": "D:\\PrunletBackup",
  "registryScope": "nativeWindows",
  "registrySessionFile": "D:\\PrunletSession\\native-session.json"
}
```

1. 通常デスクトップのターミナルで、`prunlet --config <同じ設定の絶対パス> registry-session --minutes 15 --assert-native-windows`を起動します。期限は1〜60分です。起動時にSoftwareのnative pathとtransaction接続を確認し、MSIX由来の仮想viewでの誤起動を拒否します。
2. Codexから同じexe・設定で、通常の`registry-delete`・`restore`、またはMCPの`delete_registry`・`restore_registry`を使います。dry-runも同じセッションで行います。ファイル操作は従来どおり呼出元で実行します。
3. 接続が切れた場合は、通知された`operationId`を保持してCLIの`registry-reconcile <operationId>`、またはMCPの`reconcile_registry`で記録を確認します。削除要求を自動で再送しません。

起動元はパッケージ外のプロセスであることも必要です。Store版PowerShellはtransactionに接続できてもpackage identityを持つため、このセッションの起動条件を満たしません。`pwsh`という名前だけに頼らず、使用するPowerShell 7の実行ファイルを絶対パスで指定します。絶対パスやpackage identityの不在だけでnativeと判断せず、Softwareの実体とtransaction接続の検査も維持します。

検証では`scripts/Verify-RegistrySession.ps1`の`Prepare`で作った新しい隔離scopeに対し、Codexから`Start -AssertNativeWindows`を実行します。desktop ExplorerのSID・ログオンID・実tokenを確認し、hashとread handleで固定したPowerShellと検証スクリプトだけを通常・管理者の別プロセスで起動します。管理者側はWindowsの`runas`を使い、UACが表示された場合の同意は利用者が行います。表示の有無はOSのポリシーに従い、設定変更や同意の自動操作はしません。両セッションの実token・期限・nonceを照合して開始を確定し、同じscopeの`Run`が出すpermitまではfixtureを作成しません。期限切れ・取消・親の終了・二重開始・入力改変では停止し、遅れて起動したプロセスも同じ検査を受けます。手順と確認項目は[検証手順](verification.md#レジストリの削除と復元)を参照してください。手動desktop起動コマンドは診断互換として残します。

セッションはlocal接続・同じログオン・同じexeに限定し、要求ごとに呼出元をimpersonateします。管理者側は専用の管理者clientから接続します。管理者セッションへ通常clientが接続した場合も、要求はそのclientのtokenで実行し、不足する権限を補いません。UACで別のログオン識別子になったプロセスは、同じSIDでも接続を拒否します。完全ACLの保全・復元に必要な権限が呼出元になければ拒否し、セッション自身の権限を貸しません。期限後は新しい要求を受け付けず、処理中のCoreは安全に完了またはrollbackして終了します。未接続・期限切れ・設定やscopeの不一致では停止し、呼出元の仮想viewへ切り替えません。

native scopeのmachine・SID・32/64 viewを復元記録とsnapshotへ結び付け、復元も同じscopeに限定します。scopeのない旧記録をnativeと推定しません。`registryScope`を省略した設定は従来の呼出元viewを使い、native記録をそこで復元することはできません。

## Setup（Velopack）版の配置

Windows x64には、`%LOCALAPPDATA%\PrunletApp`へ導入するSetup（Velopack）の配布物がある（梱包と配信は[配布](distribution.md#windowsの-setupvelopack)）。latestインストーラーによる`%USERPROFILE%\.local\Prunlet\bin`への配置と、上の登録手順は残る。Setup版の配置の契約は次のとおり。

- CLI・stdio MCP・待機キューのworker・保守は`%LOCALAPPDATA%\PrunletApp\current\`の`prunlet.exe`・`prunlet-maintenance.exe`から動く。nupkgへ入れるのはこの2つ（とVelopackの管理ファイル・`LICENSE`）だけで、ps1と`PRUNLET.md`は同梱しない（共通指示は`prunlet.exe`に埋め込む）。
- hookはVelopackのroot外の`%LOCALAPPDATA%\Prunlet\hook\prunlet-hook.exe`で、導入・更新の後に署名済みの`current\prunlet.exe`の複製として置く。更新の最中も名前が無い瞬間を作らない。
- 設定は`--config`の絶対パスを渡し続ける。旧導入の利用者は`%USERPROFILE%\.local\Prunlet\config.json`と`recovery`をそのまま使い、新規は`%LOCALAPPDATA%\Prunlet\config.json`。旧導入の`.local\Prunlet\bin`は消さず、互換用のシムも作らない。
- 定期保守のスケジュールタスク（毎日03:00とログオン時に`current\prunlet-maintenance.exe --config <config> maintain --apply`）は、導入・更新のフックが`Prunlet-Maintenance-<キー>`として登録し、アンインストールのフックが外す。名前・所有印・引数の契約は`integration\maintenance-task.ps1`と同じで、所有を確かめられない同名のタスクには触れない。旧導入の所有確認できるタスクは、設定を保ったまま`current`の保守exeを指す新しい名前へ移す。失敗しても導入は止まらず、`setup repair`・次の更新・ログオンで再試行する。状態は`prunlet setup status`の`maintenanceTask`に出る。
- Setup版の更新はZIPとは別で、ログオン時の`update-apply`が適用する。R2から取得したnupkgは、署名・製品名・版・エントリ集合の検査と、R2の署名付きマニフェスト（`manifests/<版>/velopack-win-x64.json`）のSHA-256との照合を通ったものだけを適用する。

ホスト設定の自動書換えも実装済みで、導入・更新の直後（Velopackのinstall・updatedフック）に、hook複製が検証済みで存在する場合だけ行う。対象は`settings.json`のhook行・`PRUNLET.md`・`CLAUDE.md`・`hooks/powershell-guard.ts`と、存在する場合のCodexの`hooks.json`・`config.toml`、Toolportの`registry.json`で、旧パス（`.local\Prunlet\bin\...`）の完全一致だけを新パスへ置換する（Toolportの旧launcher登録は直接起動へ）。書換え前に同じフォルダーへ`.<名前>.prunlet-backup-<時刻>`を作り、一時ファイルから原子的に置換し、冪等で、結果は状態フォルダーの記録と`prunlet setup status`に出る。ログオン時の更新は`update-apply`、導入処理の再試行は`setup repair`でも行える。隔離環境での確認範囲は[検証手順](verification.md#setupvelopackの梱包配信の検証)を参照する。

## 解除と復元

自動整理のWindowsタスクはCodex連携とは独立しています。次のCodex登録解除でも維持されます。タスクだけを解除する場合は、配置済み`uninstall-maintenance.ps1`へ同じexe・設定を渡します。解除後も実削除時の自動整理は行われますが、使っていない間の期限切れ整理は行われません。同じ解除で更新タスク（`Prunlet-Update-*`）も外れるため、以後はCodexのMCP起動時か手動導入でだけ更新されます。

```powershell
& (Join-Path $bin 'uninstall-maintenance.ps1') -ExecutablePath $exe -ConfigPath $config
```

```powershell
& (Join-Path $bin 'uninstall-codex.ps1') -ExecutablePath $exe -ConfigPath $config -BackupDirectory $rollback
```

隔離先へ登録した場合は同じ`-CodexHome`を渡します。exeや設定を標準配置以外へ置いた場合も、登録時と同じ`-ExecutablePath`・`-ConfigPath`を渡します。Prunlet handlerと専用マーカー内のMCP設定、Prunletが追加したhook機能設定を解除し、他のhook・MCP・設定を保持します。共通指示を登録済みの場合は、所有するAGENTS参照と専用guideも検証して解除します。利用者の編集があれば書込み前に停止します。同じ操作を繰り返しても登録は増えません。解除はexe、Prunlet設定、削除バックアップを残します。

専用マーカー内を編集した場合や、MCPマーカーの末尾から次のtableまでに利用者の値を追加した場合は、所属tableを保持するため書込み前に自動解除を停止します。内容を確認してから手動でPrunlet部分だけを解除してください。復元が必要なら、保存された記録の`target`、`backup`、`existed`を確認し、現在の変更を保全して元ファイルを戻します。記録は連携の検証と復元の必要がなくなった時点で清掃できます。
