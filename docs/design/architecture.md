# 構成と責務

製品コードは`src/rust`のRust実装で、ワークスペースの正本は[`Cargo.toml`](../../Cargo.toml)である。[MSVCターゲットの設定](../../.cargo/config.toml)でCランタイムを静的リンクし、Windowsの製品exeの実行に.NETランタイムやVCランタイムの追加導入を求めない。

- `service::Runtime`がCLIとMCPの共通実行境界となり、ファイルを`files`、レジストリと明示移行を`registry`、起動時更新の内部要求を`update`へ渡す。旧ファイルの明示移行は`registry::migration`から`migration`へ委譲する。
- `cli`はCLIの入力検証とJSON出力、`protocol::mcp`はstdio JSON-RPCを担当する。MCPは各OSで`delete_files`（`action`・`jobId`はなく、指定は`-32602`で拒否）を公開し、Windowsでは`delete_registry`・`restore_registry`・`reconcile_registry`・`list_operations`も公開する。`--config <path> mcp`として起動した場合は、起動前・引数検証の例外もstderrへ出してプロトコルstdoutを保つ。他のCLIでは例外をstdoutのJSONで返し、値名などの引数に`mcp`が含まれるだけでは出力先を変えない。
- `protocol::hook`は認識した直接削除を、POSIX（`brush-parser`のAST）・PowerShell（常駐pwshのParser）・CMD（許可制）で検査・拒否し、配置済みCLIを案内する（[詳細](hook-shell-parsing.md)）。Windowsの専用入口`prunlet-hook.exe`はCLIと同じバイナリを別名で配置する。macOSとLinuxは`prunlet --config <path> hook`で同じ実行ファイルを使う。ホストの承認・管理ポリシーを維持し、削除の自動代行や自動昇格を行わない。
- `prunlet-maintenance.exe`は同じCoreをGUI subsystemで発行した定期保守入口で、`--config <path> maintain --apply`だけを受け付ける。コンソールを作らずにレジストリ復元データを整理する。
- `platform::windows`がパス・実体・ACLの照合やWindows Shellとの接続を担当する。ゴミ箱からの復元と保持期間の管理はWindowsに委ねる。Prunletはファイル復元APIや通常の履歴圧縮入口を提供しない。
- `platform::macos`がファイルパスと実体の照合、FoundationのTrash呼び出し、署名済み実行ファイルの導入と起動時更新を担当する。
- `platform::linux`がfdを使ったパスと実体の検証、freedesktopのホームTrashへの同期移動、単一実行ファイルの起動時更新を担当する。macOSとLinuxは署名付きマニフェストによる候補選定と取得を`update::r2`・`update::manifest`で共有する。
- `app_update`（Windows専用）はVelopack管理下の導入（Setup版）の確認・取得・信頼検査・適用・登録を担当し、管理外のビルドでは何もしない。詳細は[Windows Setup（Velopack）版の更新](velopack-update.md#windows-setupvelopack版の更新)を参照する。
- Windows向けの`integration/`のPowerShellスクリプトはCodex登録、MCP起動時更新の調停、定期保守タスクの登録を担当する。製品Coreの削除処理は持たない。

権限の境界はホストのsandbox承認、Windowsの実トークン、Prunlet Coreの対象検証に分かれる。Prunlet自身は自動昇格しないが、許可された削除についてエージェントが明示的に管理者CMDを起動し、同じ配置済みCLIと設定を使う連携は別の責務である。起動成功だけを削除成功とは扱わず、拒否・結果不明を昇格で迂回しない。起動と結果確認の手順は[連携手順](../integration.md#sandboxとゴミ箱へのアクセス)に集約する。

`protocol::bounded_input`はhookとstdio MCPで入力のUTF-8とUTF-16コード単位数の上限を検査する。hookは不正なUTF-8や上限超過を検出した時点で拒否し、入力の終了を待たない。MCPは有効なUnicode空白だけの行を上限超過時も読み飛ばし、次の要求を処理する。不正なUTF-8の行は区切りまで消費し、`id`が`null`のparse error（-32700）で拒否して継続する。この種別は入力検査由来の`InvalidData`だけで、stdin読取り自体の失敗は従来どおりMCPを終了する。
