## 起動時自動更新

PrunletはAIツールに付属しない単独のアプリとして導入し、WindowsのMCPはどのMCPホスト（Codex・Toolport・Claude Codeなど）からも`integration/start-prunlet-mcp.ps1`をPowerShell 7で起動する。`-CodexHome`は任意で、省略時は実効のCodexHome（`CODEX_HOME`、なければ`%USERPROFILE%\.codex`）を判定対象にする。インストーラーは`-RegisterCodex`を明示した場合だけCodexの設定へ書き込む。

launcherが更新手順を調停し、署名付きマニフェストの取得・検証はRustの内部コマンド（`__check-release-manifest`・`__download-release-package`・`__prepare-release-package`）と`update::manifest`に任せる。`update::coordinator`が製品・登録・移行の状態遷移を、`update::package`・`update::download`がパッケージ検証と取得を、`update::budget`・`update::slot`・`update::rotation`が容量と再利用を担当する。`update::gate`は通常CLI・MCP・保守の開始前に更新状態を検査する。hook専用の`prunlet-hook.exe`はこのgateを通らない。

### 照会と適用

起動時照会はR2の最新ポインタ（`latest/<runtime>.json`）を取得し、実行中のexeに組み込んだ公開鍵で署名を検証する。導入済みより版が厳密に大きければ、版付きマニフェスト（`manifests/<版>/<runtime>.json`）を取得し直して版・commitを再照合し、その不変URLからリダイレクトなしでZIPを取得して長さとSHA-256を照合する。launcherは、候補のstageの3つのexeがAuthenticode（Valid・署名者・タイムスタンプ）を満たし、製品版リソースがマニフェストの`<版>+<commit>`と一致することを、切替前に確かめる。GitHubの認証は使わない。失敗時は何も適用せず延期し、更新状態が`idle`なら現行版で起動する。

候補は、更新protocolと保管形式が互換のものだけを準備する。どのcommitを配ってよいかはクライアントでは判定せず、配信workflowの検査と署名に任せる（[配布手順](../distribution.md#署名付きマニフェスト)）。既存の製品・登録の所有とhashを確認し、旧CLI/MCPと保守exeを同時にwrite排他できなければ変更せず延期する。hookは独立exeとして継続し、旧プロセスを終了させない。

固定の更新状態は製品切替・登録・移行の再開と更新cacheの所有確認・再利用に限り、ファイル操作履歴には使わない。途中状態では通常CLI/MCPと保守を止め、候補からレジストリ移行を再開する。移行開始後は旧exeへrollbackせず、registryが利用可能になってからsource-infoとidleを確定する。書込みや置換が不明なときは保全して自動再送しない。

### cacheと状態

stageは再帰削除せず、完了した世代を同じ所有確認で再利用し、未適用stageは基準を作り直して更新を続ける。更新cacheはレジストリ復元領域とは別に2 GiBを上限とし、予算不足を自動削除で回避しない。インストーラーは`phase`が`idle`以外なら導入を拒否する。詳細は[stageとcache](../agents/startup-update-cache.md)を参照する。

### 更新タスクと導入mutex

MCPホストがMCPを起動しないPCでも追従させるため、インストーラーは更新タスク（`Prunlet-Update-<識別子>`）を登録し、MCPを起動せず同じ照会・延期・切替だけを毎日12:30とログオン10分後に行う。MCP起動時の更新とは`Global\Prunlet-Startup-`のmutexで直列化する。導入mutexの鍵は出荷済みの実装と互換を保つ。詳細は[更新タスクと導入mutex](../agents/update-task-install-mutex.md)を参照する。

### 配布と検証

配布元はCloudflare R2（`https://prunlet.kagayoi.com`）だけとし、GitHub Releaseは使わず、タグは配信workflowの起点にだけ使う。mainのcommitに付けた軽量タグ`v<版>`のpushで`.github/workflows/prunlet-release-package.yml`が動き、ref検査（`scripts/Assert-PrunletReleaseRef.ps1`）の後に、ビルド・署名・梱包・検証・R2配置を進め、検証済みZIPを新規作成のみの不変キーへ置いて署名付きマニフェストを発行する。署名用Secretsとマニフェストの署名鍵は、タグ`v<x.y.z>`だけを許可したEnvironment `release`に置く。工程は[公開の順序](../distribution.md#公開の順序)、署名は[署名](../distribution.md#署名)を参照する。CLIを署名してからhookへ複製して同一hashを保つ。

取得側は署名・製品・repository・runtime・asset名・キーの完全一致・上限・版の後退防止と、パッケージ内のcommit・runtime・製品hashを検証する。`main`の子孫判定やGitHub APIの照会は行わず、ソースとビルドの対応は署名鍵を持つ配信workflowへの信頼に依存する。移行前のlauncher向けasset ID形式の内部コマンドは残るが、新しいlauncherは使わない。R2への移行前の版は新しい版を検知できないため、インストーラーの再実行で再導入する。
