# Windowsのファイル・フォルダー削除

Windowsのファイル・フォルダー・レジストリ削除は、配置済み共通指示のexe・設定の絶対パスを使い、最初から`cmd.exe`・`login: false`でPrunlet CLIを呼ぶ。空白・Unicode・多数・長いファイル対象は絶対パスのUTF-8 JSON一覧を`delete [--dry-run] --paths-file <絶対パス>`で渡す。レジストリは`registry-delete --view <32|64> ... -- <single-key-path>`を使う。exe・設定自体をCMDで安全に表現できない場合は実行前に同じCoreのMCPを選ぶ。拒否された削除を別shell・Prunletへ付け替えて再試行しない。詳細は[連携手順](../integration.md)を参照する。

ファイル・フォルダーは通常Windowsのゴミ箱へ移し、操作記録自体を作らない。末尾名がWindows予約名の実在する通常ファイルだけは、元実体と親・名前・属性を固定して照合し、追加確認やShell試行なしで永久削除する。予約名の祖先・ディレクトリ・reparse pointはこの例外に含めない。通常名の対象は、Windowsが対象をゴミ箱には大きすぎると明示した場合、またはゴミ箱利用不可を返し対象ボリュームの即時削除設定を確認できた場合で、保持した実体と再固定した名前・親・属性が一致した場合だけ、同じ要求内で元の名前を永久削除する。即時削除設定は実効ユーザーとボリュームを照合して各削除直前に再確認する（原子的固定はできない）。それ以外の失敗や不明な結果からは永久削除へ切り替えない。操作ID・PIDL・File ID・内容hash・size・ACL snapshotを復元用に永続化せず、manifest・monitor・index・retirement・復元stageを新規作成しない。ゴミ箱の復元と保持管理はWindowsへ任せ、CLI/MCPのファイル復元を追加しない。`allowedRoots`は互換入力で、削除対象フォルダーの許可リストを設けない。独自退避・コピーfallback・自動昇格・リンク先走査を追加しない。中央metadata・レジストリ専用namespace・未移行の旧領域とその祖先を保護する。

ファイル結果のDTO・状態・dry-runの契約は[削除のデータフロー](../../DESIGN.md#削除と復元のデータフロー)を維持し、`failed`と`ambiguous`を非成功として返す。不明な削除を自動再送せず、元対象とWindowsゴミ箱を確認する。

Codexの`exec_command`が正式なsandbox権限要求に対応し、実効設定で要求が必要かつ許可される場合は、ファイル・フォルダーの実削除を初回から`sandbox_permissions: "require_escalated"`で申請する。要求が不要・未対応・禁止の場合は実効設定と正式な承認経路に従う。dry-runをゴミ箱アクセス許可の証拠にしない。

Windowsの管理者起動はsandbox権限申請と区別する。許可済みの削除に管理者権限が必要なら、ホストの許可範囲で管理者CMDを起動し、同じCLI・設定を使って結果を確認する。UAC同意を代行せず、拒否・不明結果を迂回しない。再実行条件は[sandboxとゴミ箱へのアクセス](../integration.md#sandboxとゴミ箱へのアクセス)に従う。

## 大文字と小文字を区別するフォルダー

- case-sensitive属性のフォルダーを含むツリーは拒否しない。`verify_handle`が最終パスを完全一致で比べ、子のパスは列挙した正確な名前から作るので、`Case.txt`と`case.txt`は別の実体として永久削除（`permanent_delete`）と待機キューの受け付け（`Snapshot::capture`）を通る。
- 捕捉後に大小違いの名前が足された場合、同期の永久削除は各フォルダーを消す直前の`directory_is_empty`で止まり、捕捉済みの子は消えている。名前一覧の照合は待機キューの基準（`Snapshot::verify`と`matches_tree`）だけが行う。
- 保存領域（metadata・設定・記録の置き場）は区別フォルダーを拒否し（`reject_case_sensitive`）、Prunletは属性を外さない。
- 1回の要求で`X\a`と`X\A`を両方指定すると、`reject_overlapping`が大小を無視して比べるため要求全体を拒否する。要求を分けるか、親を`--recursive`で渡す。
