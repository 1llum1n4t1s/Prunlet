# Codexとの連携

PrunletはWindows向けCLIとstdio MCPを同じexeで提供します。Codexの`PreToolUse` hookは同じビルドから配置した独立exeで入力を検査し、認識した直接削除を拒否してCLI手順を案内します。入力の自動置換や削除は実行しません。PowerShellはMCP起動時の更新確認と導入・登録・ビルド・E2Eで使います。

## 準備

通常は[READMEのlatestインストール手順](../README.ja.md#インストールと更新)を使います。`https://prunlet.kagayoi.com`の署名付きマニフェスト（`latest/<runtime>.json`）を固定の公開鍵で検証し、それが指す署名済みの更新ZIPを取得・照合して、exe・連携スクリプト・共通指示を`%USERPROFILE%\.local\Prunlet\bin`へ配置します。`-RegisterCodex`で下記の共通登録も実行できます。ローカルクローン内のファイルを実行元に登録しません。

登録後のMCP起動時には配置済みの起動スクリプトが、Rustの内部コマンドで同じ署名付きマニフェストを検証し、導入済みより版が大きい場合だけ候補を準備します。候補の3つのexeはAuthenticodeと製品版（`<版>+<commit>`）を確かめてから切り替えます。GitHubの認証は使いません。配布元をR2の署名付きマニフェストへ移す前の版（GitHub Releaseで配布していた版）は新しい版を検知できないため、同じインストーラーを一度だけ再実行して再導入します。旧MCP・保守プロセスの使用中は切替を延期し、フック用exeは切替中も独立して動作します。更新状態・候補の所有と互換性を確認できない場合は保全し、自動再送や旧版への無条件な巻戻しを行いません。レジストリの移行が必要な更新では新しいexeで既存の明示移行を完了させ、復元記録を維持します。最初の導入・既存の旧フック定義からの移行にはCodexでのフック信頼が必要です。

## エージェント共通指示

`-RegisterCodex -RegisterAgentInstructions`を明示すると、Codex homeの`PRUNLET.md`を配置し、共通`AGENTS.md`の先頭へ管理マーカー付きの参照と、配置済みexe・設定の絶対パスを追加します。各リポジトリへの記載は不要です。ファイル・フォルダー削除では最初から`cmd.exe`・`login: false`のPrunlet CLIを使います。空白・Unicode・多数・長い対象パスは`--paths-file`で渡します。exe・設定のパス自体をCMDで安全に表現できない場合は、実行前に同じCoreのMCPを選びます。拒否された削除を別shellやPrunletへ付け替えて再試行しません。

1回に渡せる件数は、Windowsの同期`delete`・`delete --dry-run`が1024件・`--paths-file`4 MiB、macOS・Linuxの同期が`--paths-file`で256件・1 MiB（`-- <paths>`はCoreの4096件まで）、MCPの`delete_files`が256件です。上限を超えた要求は何も変更せず全体が拒否され、エラーが「ポリシー拒否ではない入力上限」であることと分割方法を示します。エージェントへの分割手順（同じ一時フォルダーへ分けた配列ファイルを置く、フォルダー全体が許可されている場合だけ親を`--recursive`で1件渡す、実行後の`failed`・`ambiguous`は再送しない）は共通指示`PRUNLET.md`に置いており、ここでは複製しません。上限の根拠は[削除と復元のデータフロー](../DESIGN.md#削除と復元のデータフロー)を参照してください。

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

再帰永久削除は2パスで行います。パス1で、根だけをパスで開き、以降の子は親のhandleからの相対openで前順に捕捉して全handleを保持します。パス2で、後順に空であることと即時削除設定を再照合し、固定したhandleで削除します。ジャンクション・シンボリックリンクはリンク自体を消し、中へは降りません。未対応のreparse tagは`Unsupported reparse point`として拒否します。時刻による変更検知は行いません。多重リンクのファイルも通常どおり削除し、ほかの別名は消しません。照合に失敗した場合は、失敗した子の絶対パスと識別情報を`error`へ返します。

共通排他が必要な操作は`maintenance.lock`が解放されるまで待ち、取得後に続行します。この固定ロックは操作記録ではなく、競合解消のために削除しません。60秒を超える待機でも、時間だけを理由に失敗せず、待機中は元対象と復元データを保全します。保持プロセスが終了するとOSがロックを解放します。

1秒以上の待機はstderrへ経過時間を出し、以後5秒おきと取得時に通知します。CLIのstdoutは最終JSON専用です。MCPの`tools/call`に`params._meta.progressToken`を指定すると`notifications/progress`で受け取れます。最終応答後は通知を送りません。

独立したファイル対象はprocess共通のworker上限内で処理します。同一対象・親子の競合は排他します。MCP要求の並行数とfile worker数を区別し、registry privilege変更をfile workerと並行させません。

使用中のDLLやファイルはWindowsが移動を拒否する場合があります。Prunletはコピー・属性やACLの変更・利用プロセスの終了で拒否を回避しません。失敗や不明状態は元対象とゴミ箱を確認してください。

ファイル削除の失敗はCLI/MCPの`error`に対象パス・HRESULT・取得できたWin32エラー番号を含めます。Win32エラーから導出するHRESULTはその由来も明記し、APIが返したHRESULTと区別します。共有・ロック違反と削除元へのアクセス拒否では、Restart Managerの照会で、観測できた保持元のPID・名前を`Lock diagnostics observed: PID n (name), ...`の形で返します。保持元が特定できない場合は`Lock diagnostics: no current Restart Manager file user was identified.`、照会できない場合は`Lock diagnostics unavailable ({reason}); ...`です。プロセスの走査・起動元・ロード済みモジュールの診断は1.0.60で廃止しました。拒否そのものは保持元や原因の証拠ではありません。診断は失敗後の現在値であり、権限不足・プロセス終了・時間や件数の上限により全保持元を特定できるとは限りません。ディレクトリ配下のファイルハンドルは列挙せず、リンク先も走査しません。特定できない場合はその旨を返し、診断によって削除状態の変更・自動再試行・プロセス停止は行いません。

永久削除の要求が受理された後、削除用ハンドルを解放しても名前の状態を確認できなかった場合は、確認できなかった項目と到達段階を`error`に示し、`ambiguous`で停止します。Win32エラー5はアクセス権の制限だけでなく、別のハンドルが残っていて削除待ちの場合にも返るため、番号だけでは原因を断定できません。削除の完了や復元可能性を推測せず、元の場所とWindowsのゴミ箱を確認してください。

Cargoのビルド出力と一時領域は指定した外部ビルド領域へ隔離します。用途を終えた領域の保持・清掃は[検証手順](verification.md#検証後の保持と清掃)に従います。

## 使用中のファイル（待機キューの廃止）

通常の`delete`は共有・ロック違反を自動再送せず、`failed`として返します。1.0.60で、使用中の対象を待機させるCLIの`delete-queue`・`delete-queue-status`・`delete-queue-cancel`と、MCPの`delete_files`の`action`・`jobId`引数、macOSの待機キューを廃止しました。廃止したCLIコマンドは全OSで明示エラー（終了コード1）、MCPの`action`・`jobId`は`-32602`で拒否します。使用中の理由は`error`の診断（Restart Managerが示した保持元）で確認し、保持元が解放されたことを確かめてから、元対象を確認したうえで改めて依頼します。結果が分からない場合は、元対象とWindowsのゴミ箱を確認し、自動再送しません。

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

対応するtool名は`Bash`、`exec_command`、`functions.exec_command`、PowerShellツールです。入力は`tool_input.command`または`tool_input.cmd`を読みます。対象外toolにはexe単体で`{}`を返し、検査できない入力は拒否します。解釈の系統は入口で1つだけ決めます。`Bash`ツールはPOSIX、PowerShellツールはPowerShellで、`exec_command`系は`shell`の名前で決めます（入口の規則T1〜T8は[DESIGN.md](../DESIGN.md#フックのshell解析境界)）。認識した直接ファイル削除は理由とPrunlet CLI手順を付けて拒否し、入力の自動置換を行いません。PowerShellは常駐するpwshの公式Parserで構文木を読みます。pwshが無いときは、PowerShellの解析が要る入力だけを拒否します。

`exec_command`系の`tool_input.shell`は、Codexの`detect_shell_type`と同じ照合（大文字と小文字を区別し、完全一致のあとに場所と拡張子を外した名前で再照合）で系統に引きます。`pwsh`・`powershell`はPowerShell、`cmd`はCMD、`bash`・`sh`・`zsh`はPOSIXです。ただしWindowsでは、Codexと同じくフックのプロセスのPATH（PATHEXTつき）と退避先（`/bin/bash`・`/usr/bin/bash`・`/bin/sh`・`/bin/zsh`）からその実行ファイルを探し、見つからなければCodexがcmd.exeで実行するためCMDで読みます（Windows以外は探しません）。未指定はWindowsではPowerShell、それ以外ではPOSIX、未知の名前はWindowsではCMD、それ以外ではPOSIXです。複数の系統で重ねて読むことはなく、構文エラーはどの系統でも拒否します。名前でシェルと分かる位置（`bash`・`pwsh`・`cmd`など）は、コマンドの引数のどの位置にあっても、そのシェルの系統で検査します。shell未指定の扱いに伴う限界は[検出保証の範囲外](#検出保証の範囲外)に書いています。

CMD（`cmd /c`・`/k`・`/r`の本文、`shell=cmd`の入力、`forfiles /c`、`.bat`・`.cmd`の引数）は、字句解析を持たない許可制で読みます。本文を`&`・`|`・`(`・`)`・改行で文に分け、削除語（`del`・`erase`・`rd`・`rmdir`と削除コマンド名の表）が語として現れたら拒否し、cmd.exeが読み直して語を作れる`^`・`%`・`!`を含む本文も、削除と無関係でも拒否します。動的な部分（`$X`など）を含む`cmd`の本文も拒否します。先頭語がフックの`--cli-executable`と正規化後に一致する配置済みのPrunlet CLIは、`&`・`|`で連結しない限り許可します。規則C1〜C8の詳細は[フックのCMD規則](agents/hook-cmd-rules.md)です。

次のように書き換えてください。

- Windowsの操作はPowerShell（PowerShellツール、または`exec_command`の`shell=pwsh`）で直接書き、`cmd /c`を経由しません。`cmd /c "echo %PATH%"`のように`%`・`!`・`^`を含む本文は、削除と無関係でも拒否されます。
- Prunlet CLIはcmdを経由せず、PowerShellから`& '<prunlet.exe>' --config '<config>' delete --paths-file <json>`と直接起動します。cmdを経由する呼び出し（`cmd.exe //d //c "<prunlet.exe> --config <config> delete …"`など）も、本文の先頭語が`--cli-executable`と一致し、`&`・`|`で連結しなければ通ります。連結する場合や、`%`・`!`・`^`を含む引数が要る場合は、PowerShellから直接起動してください。
- `if`・`for`・`call`・`start`に特別な規則はなく、文の中の削除語（C2）と、`cmd`・`pwsh`・`sh`・`forfiles`・`reg`・`Start-Process`など呼び出し先の本文の再検査で判定します。`for /f`のコマンド集合に削除語があれば拒否され、なければ通ります。`.bat`・`.cmd`は、引数に削除語を含めない形で起動します（C7）。Git Bashの`start`は実体が`$COMSPEC //c start 引数…`を実行するため、`start`の全引数をcmdの本文として読みます（`%`を含むURLや動的な引数は拒否され、`COMSPEC`へ`cmd`以外を代入する形も拒否されます）。
- `set X=1 & echo %X%`のように、同じ入力の中で定義した変数でも、`%`・`!`を含む本文は拒否されます。値はPowerShellの変数に持たせます。
- 管理者権限が要る起動は、[固定形](#sandboxとゴミ箱へのアクセス)の`Start-Process cmd -Verb RunAs`と、次の許可リストに登録した実行ファイルの起動だけが通ります。それ以外の`-Verb`付き`Start-Process`は拒否されます（S7）。

管理者起動の許可リストは、レジストリ`HKLM\SOFTWARE\Prunlet\Hook`の値`ElevatedExecutables`（REG_MULTI_SZ、1行に1つの絶対パス）です。Claudeが書けない場所であることが要件のため、`config.json`には置かず、書き込み用のCLIも用意しません。本人が管理者のPowerShellで登録します。読めない値・不正な値は空として扱い、拒否側に倒します。

```powershell
New-Item -Path 'HKLM:\SOFTWARE\Prunlet\Hook' -Force | Out-Null
New-ItemProperty -Path 'HKLM:\SOFTWARE\Prunlet\Hook' -Name ElevatedExecutables -PropertyType MultiString -Value @('C:\Program Files\Shisui\Shisui.exe') -Force
```

登録は、導入済みで管理者だけが書ける場所（`C:\Program Files\`配下など）の実行ファイルにします。デバッグビルドの出力先（ユーザーが書けるフォルダー）を登録すると、Claudeがその中身を書き換えて管理者として実行できてしまうため、登録する場合はこのリスクを承知のうえで行います。

- 登録するパスは字句だけで検査します（正規化はしません）。`X:\`で始まり、区切り間の文字は`[A-Za-z0-9 _.-]`、末尾は`.exe`、260文字以内です。`..`・`.`・末尾のドットや空白・`~`・代替データストリーム・`/`・`\\?\`・UNC・ワイルドカード・相対パスは無効です。任意ドライブの`Windows`配下と、`--cli-executable`と同じパス、`prunlet`で始まる名前、インタープリター・シェル・LOLBin・Prunlet自身（`cmd`・`pwsh`・`powershell`・`bash`・`wsl`・`bun`・`node`・`python*`・`dotnet`・`mshta`・`rundll32`・`regsvr32`・`msiexec`・`reg`・`explorer`・`sudo`・`runas`・`psexec`・`prunlet`など）は、登録しても無効です。
- 起動パスとの照合は、ASCIIの大文字・小文字を区別しない完全一致です。
- 通る形は、`Start-Process`・`saps`・`start`に、静的な`-FilePath`または位置引数1つ、`-Verb RunAs`、任意で`-Wait`・`-PassThru`・`-WindowStyle`・`-WorkingDirectory`を付けたものだけです。`-ArgumentList`・リダイレクト・`-NoNewWindow`・`-Credential`・環境系の引数・省略形・`-名前:値`の形・重複は拒否します。登録と一致してもS7だけを外し、他の検査は続けます。BashやcmdからのpwshのネストにもPowerShellと同じ判定を使いますが、`pwsh`・`powershell`が入れ子で起動される場合は`-NoProfile`（略記可）が先頭側のオプションにあるときだけE1を使い、無ければS7で拒否します（プロファイルの`$PSDefaultParameterValues`による引数注入を避けるため）。この判定は、PowerShellツール直下の`pwsh -c`にも同じく働きます。規則IDはE1です。
- 残るリスク: 登録したパスの中身をClaudeが書き換えられる場合（デバッグビルドの出力先など）、確認なしで管理者として実行されます。導入済みで管理者だけが書ける場所（Program Filesの署名済みexeなど）の登録のほうが安全です。
- 残るリスク（防ぎきれていないもの）: (a) 入れ子のpwshに`-NoProfile`が無い場合、PowerShellプロファイルの`$PSDefaultParameterValues`で`Start-Process`に引数を足せる（上の`-NoProfile`の条件で防ぐ）。(b) 昇格したプロセスが`HKCU\Environment`の`DOTNET_STARTUP_HOOKS`・`COR_PROFILER`・`CORECLR_*`などを読む可能性がある（未実測）。(c) `-WorkingDirectory`の場所から設定ファイルやDLLを読み込む可能性がある（未実測）。

判定の実装は[PowerShell解析](agents/hook-powershell-analyzer.md#許可リストによる昇格)、規則表の行群は`elev_allow_*`・`elev_deny_*`（[規則表](agents/hook-rules-table.md)）です。

拒否例・通過例と、許容する誤拒否の一覧は[フックの規則表](agents/hook-rules-table.md)（`rules.json`）にあります。

wrapper（`sh -c`・`pwsh -EncodedCommand`・`Start-Process`・`cmd /c`・ssh先のコマンド文字列など）は、中身を同じ規則で再検査します。検査できない形と、入れ子が深すぎる形（ラッパー4段・括弧64段）は拒否します。前置コマンド（`sudo`・`env`など）は実際のコマンドを再検査します。`setsid`・`doas`・`watch`・`parallel`・`sudo -s`などは本文を再検査し（動的な本文は拒否）、`su`・`runuser`・`sg`・`script`・`flock`は位置を見ない保守的な検査をかけます（動的な引数は拒否し、静的な引数は本文の候補としてPOSIXで検査します。`runuser -u 利用者 --`の後ろの動的な引数だけは通します）。表に無い未知のコマンドの`-c`はただのオプションで、値が動的なら検査せず、静的なら先頭の語だけを削除語と照合します（`wc -c "$f"`・`gcc -c "$src"`・`jq -c '.items[]'`は通ります）。`Set-Alias`・`New-Alias`・`sal`・`nal`は値にかかわらず拒否し、`alias:`・`function:`のパスを読み取り系以外のコマンドが引数に取る形も拒否します（G1）。読み解かない未知のコマンドは、引数に削除コマンド名と完全に一致する語（`/bin/rm`のようにパスのbasenameが一致する語を含む）があるとき拒否します（`find`・`grep`などの検索系の位置引数パターンは除く。規則G1）。ssh先のコマンド文字列に削除語があれば拒否します（規則H1）。個々の規則と例は`src/rust/protocol/hook/rules.json`にあり、[DESIGN.md](../DESIGN.md#フックのshell解析境界)と[フックのCMD規則](agents/hook-cmd-rules.md)に従います。内部の失敗や期限切れは拒否側に倒し、stdoutは常にJSON1行・終了コード0です。

Codexの`exec_command`の`shell`は、上の表のとおり系統を決めます。PowerShellで読んだ入力が構文エラーなら拒否するため、別のshellの書き方（ヒアストリングなど）は安全側に拒否されることがあります。SSHの存在や接続先の名前を使った削除の素通し例外は設けません。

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

先頭のASCIIコメントはGit Bashによる先頭スラッシュのパス変換を避けます。Base64は暗号化ではないため、秘密をコマンドやログへ埋め込まないでください。フックは`-EncodedCommand`の値（`-e`・`-ec`・`-enc`などの短縮、`/`・全角ダッシュ、`-EncodedCommand:<base64>`の直結を含む）を、どの経路のpwshでも復号し、他のPowerShell本文と同じ規則（常駐pwshのParserによる構文木）で検査します。値が動的な場合と、復号できないBase64は拒否します（P4）。復号本文の削除は拒否し、SSHへ渡す引数（ヒアストリングの変数を含む）は、リモートで解釈される系統を決められないため、削除語の字句検査で拒否します（H1）。上の例の`printf 'hello from Mac\n'`のように削除語を含まなければ通ります。shell不明の元コマンドをSSH名だけで許可する例外はありません。検出を保証しない範囲は[検出保証の範囲外](#検出保証の範囲外)にまとめています。

登録するWindows hookコマンドは`<Systemのcmd.exe絶対パス> /d /c call "<prunlet-hook.exe>" --config "<config>" hook --cli-executable "<prunlet.exe>"`です。`prunlet-hook.exe`は`prunlet.exe`と同じexeを同じフォルダーへ別名で配置した入口で、ファイル名によりhook入口として動作し、この5引数の形（configと`--cli-executable`はどちらも絶対パス）だけを受理して、それ以外は理由付きで拒否します。`--cli-executable`の値は拒否時に案内するCLIの実行パスです。Codexは環境の既定シェルをフックへ引き継ぐため、CMDを明示して`call`をCMD内で実行します。登録パスにCMD再展開文字やPowerShellの展開文字（ドル記号・バッククォート）が含まれる場合は、書込み前に自動登録を拒否します。旧`--hook-script <script>`は互換引数として受理するだけで、PowerShell backendを起動しません。更新で配置済み旧backendを退役させる際は、製品バックアップを保全してCoreによるWindowsゴミ箱への削除を使います。

hookは入口から9秒で判定を返します（期限を過ぎたら拒否）。Claude CodeのPreToolUseはhookに設定した`timeout`を超えると検査なしで実行されるため、`timeout`は判定の期限より長い10秒以上にします。それでもタイムアウトする場合は、`timeout`を延ばして隠さず、計時の記録で遅れた区間を確かめます。各起動の計時は`--config`と同じフォルダーの`.prunlet-hook-timing.<UTC曜日>.jsonl`に追記されます（コマンド本文は記録しません。形式は[フックの計時の記録](agents/hook-timing-log.md)）。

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

レジストリ限定の素通し例外はありません。認識した`Remove-Item`・既定alias、`Remove-ItemProperty`・`rp`と`reg[.exe] delete`を拒否します。`reg query`は通過します。`echo`など未知のコマンドの引数は、削除コマンド名と完全に一致する語があれば拒否し（G1）、それ以外の文字列は通過します。`{}`は実行許可ではなく、他hookとホストの承認へ判断を委ねる応答です。

拒否理由は`Prunlet rejected this command: <category>; detected token "<x>"; interpretation=<POSIX|PowerShell|CMD>.`の書式で、規則IDを含みます（1.0.60で文言と規則IDを変更しました）。shell情報がない・未対応の場合は候補としての解釈であり、ローカル削除と確定したものではないと説明します。検索文字列やリモートスクリプトの引用が別shellで命令と解釈される可能性を区別し、Windows用CLIの案内をリモート削除へ適用しません。検査不能な構文や入力は、その原因を返します。

削除命令を検知していない拒否（構文を静的に検査できない場合）は、原因と書き換えの方向、ファイル削除用CLIの1行だけを返し、削除の詳しい案内は付けません。拒否のたびにエージェントの文脈を大きく消費しないためです。削除命令を検知した拒否は、従来どおり次の案内を付けます。

削除と無関係な定型の構文は検査不能として扱いません。POSIXは型付きのASTを巡回して検査し、データとして読める引用・ヒアドキュメント本文は、受け取る文が削除を実行しない形のときだけ読み飛ばします。実行名の位置のブレース展開や動的な実行名など、実行されるコマンドを静的に決められない形は拒否します。`mkdir -p x/{a,b}`のように引数の位置にあるものは通します。検索系コマンドの検索語（`grep "rmdir"`）は通ります。PowerShellは構文木で、代入・パイプ・サブ式・メソッド呼び出しを読み、検査できない動的な形を拒否します。

拒否時は配置済みexe・設定で、ファイルには`delete --paths-file <absolute-json-file>`、レジストリには`registry-delete --view <32|64> [--value-name <literal-name> | --value-name=] [--recursive] -- <single-key-path>`を最初からCMDで使う手順を案内します。レジストリで成功した`operationId`を保持し、`registry-restore <operationId>`（`restore`もレジストリ専用の別名）で非上書き復元します。ファイル・フォルダーは操作IDを保存せず、`recycled`の項目だけをWindowsのゴミ箱で復元できます。MCP代替入口は`delete_registry`・`restore_registry`です。view必須、既定値の空文字、完全ACLの権限とKTMの境界は[レジストリの削除と復元](readme/registry-deletion.md)を参照してください。削除許可とホスト承認を維持し、拒否対象を別経路で再試行しません。hook自身は削除も自動置換も行いません（PowerShellの構文解析のために、ユーザー限定の名前付きパイプで常駐pwshを起動します。詳細は[PowerShell解析](agents/hook-powershell-analyzer.md)）。

MCPの1行とhookの入力全体は、UTF-16の文字数で1,048,576文字まで受理します。MCPは空白だけの行を従来どおり無視します。それ以外の超過行は残りを改行まで読み捨ててエラーを返し、次の要求を処理します。不正なUTF-8を含む行も改行まで読み捨て、`id`を`null`にしたJSON-RPCのparse error（-32700）で拒否して次の要求を処理します（stdinの読取りそのものの失敗では従来どおり終了します）。hookは上限超過を検出するとEOFを待たず拒否します。読み取り中も保持する入力をこの上限までに抑えます。

### 検出保証の範囲外

このhookは任意コードの全削除を検出する境界ではありません。静的に決まらない実行名・本文は拒否しますが、次は検出を保証しません。

- 削除コマンド名の表にない手段（`git clean`・`robocopy /mir`・`rsync --delete`・`truncate`、上書き移動など）と、名前が`Delete*`などの危険なメソッドの表（S5）に当たらない.NETのAPI。
- Windowsで`shell`を指定しない`exec_command`はPowerShellの1系統だけで読むため、bashの書き方（`>&-rm -f x`・`<&-unlink x`）はコマンド名`-rm`・`-unlink`と読まれて許可されます（Codexが実際にはcmdで実行した場合だけ削除が走ります）。逆に、bashの書き方の命令がPowerShellの構文エラーとして拒否（`S1`）されることもあります。
- 未知のコマンドの静的な`-c`の値は先頭の語だけを削除語と照合するため、`foo -c 'cd d && rm x'`のように2語目以降にある削除語は見逃します（表に載せた`su`・`runuser`・`sg`・`script`・`flock`の本文は全体を検査します）。
- 他言語のコード（`python -c "os.remove()"`・`node -e`など）と、外部ファイルの中身（`.bat`・`.cmd`・`pwsh -File`のスクリプト）。引数だけを検査し、ファイルの内容は読みません。
- 引数の1語が削除コマンド名と完全一致しない形で、別のプログラムにコマンド文字列を渡す道具（`schtasks /tr`・`runas`・`wmic process call create`・`psexec`・`wt`・`conhost`など。G1は完全一致だけを見ます）。
- 拡張子のない名前が`.cmd`・`.bat`に解決される起動。
- 入力の外で定義された環境変数の値、`for /f`が読むファイルの中身、対話型shellへ後から送る入力。
- 昇格の経路のうち、`-Verb`を使わない起動と、`Start-Process`以外の起動。(a) マニフェストが`requireAdministrator`のexeは、`-Verb`なしでも昇格します。(b) Windowsの`sudo`は前置コマンドとして本文を再検査するだけで、昇格自体は止めません。(c) `[Diagnostics.Process]::Start`と`ProcessStartInfo.Verb`への`runas`の指定は、未実測です。許可リストの残るリスクは[管理者起動の許可リスト](#hookの検査範囲)の説明に書いています。

Prunletのローカル絶対パス検査・復元データ保存先の保護はCLIとMCPの入口で別途適用されます。通常の削除例とJSON一覧の制限は[ファイルの削除と復元](readme/file-deletion.md#windows)を参照してください。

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
