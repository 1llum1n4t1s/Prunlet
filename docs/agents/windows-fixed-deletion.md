# Windows固定削除と失敗診断

[削除と復元のデータフロー](../design/file-deletion-dataflow.md)から分けた、固定handleによる永久削除と診断の詳細。判断は`files/decide.rs`の純粋関数に集約し、`files::recordless`は観測（`observe`）→判断（`decide`）→実行の順で進める。テストの障害注入は呼び出しごとの`Probe`（`DeleteContext { config, progress, probe, workers }`）で行い、グローバルな注入は持たない。独自のゴミ箱（退避フォルダー）は作らない。

## 永久削除へ進む条件

- 予約名ファイル・サイズ超過・確認済み即時削除設定の3経路だけが固定削除へ進む。予約名の祖先・ディレクトリ・リンクは例外に含めない。
- サイズ超過はWindowsが大きすぎると明示した場合に限る。即時削除設定は、Shell応答が0x80270036で生成先や別原因の失敗がなく、実効ユーザーSIDと対象ボリュームGUIDのNukeOnDeleteがDWORDの1で、user/machineのNoRecycleFilesポリシー値が無い場合だけ受理する。
- 設定はShell前後と各固定削除直前に再照合し、不明・不一致は保全する。NukeOnDeleteは公開API契約ではなく原子的に固定できないため、確認直後の変更やABA競合は排除できない。フォルダーの進捗通知は失敗と扱わない。

## 固定削除の手順

- 共有inspectionで元実体を保持し、DELETE非共有のhandleで親・名前・ID・属性を再照合して、そのhandleへ削除を設定する。ハードリンクの別名は特別扱いせず（保護は廃止した）、多重リンクのファイルも通常どおり削除する。
- フォルダーの木は2パスで削除する（`files/recordless/tree.rs`）。パス1（`capture_tree`）はrootだけをパスで開いて要求時に固定した実体と最終パスまで照合し、以降の子は、列挙したフォルダー自身のhandleからの相対open（`platform/windows/relative.rs`、`NtCreateFile`の`RootDirectory`）で、前順（親が子より前）に1回ずつ開いて全handleを保持する。名前は完全一致で開き（`OBJ_CASE_INSENSITIVE`を付けない）、`FILE_OPEN_REPARSE_POINT`でリンク自体を開く。open回数はentry数に比例し、同時に開くhandleは捕捉済みentry数に比例する。深さの上限は設けず、再帰はヒープ上のスタックで行う。rootの祖先はパス1の間だけ固定する。子ごとに祖先を辿り直さない。
- パス2は後順（子が親より前）で、各entryの削除直前にフォルダーの空を確認し、即時削除設定を再照合し、固定handleへ削除を設定する。rootだけは最後にパスで名前を再照合し、消失もパスで確認する。時刻による照合は行わず、実体の同一性は列挙値のFile ID・属性・reparse tagと開いたhandleの照合で担保する。照合失敗は子の絶対パスと識別情報を診断に含めて停止する。
- ジャンクション・シンボリックリンクはリンク自体を削除し、中へ降りない。対応しないreparse tagは`Unsupported reparse point`として拒否する。再帰指定のない非空フォルダーは拒否する。
- Shellの全結果を受けてから開始する。独立した実体はworker上限内で並列に処理する（[並列削除](delete-concurrency.md)）。
- 予約名ファイルは、削除設定前の照合失敗なら`failed`、試行開始後の失敗や名前消失を確認できない場合は`ambiguous`。サイズ超過・即時削除設定は既にShellを試行済みなので、固定削除前の照合失敗も`ambiguous`とする。
- 削除設定は常にPOSIX削除（`FILE_DISPOSITION_POSIX_SEMANTICS`）を先に要求する。外部プロセスが共有削除許可付きのhandleを保持していても、削除handleを閉じた時点で元名が外れる。ファイルシステムが非対応として設定自体を拒否した場合（Win32 1・50・87）だけ、同じhandleへ従来の削除設定を要求する。拒否は削除未開始なので再送に当たらない。
- 削除要求の受理後にhandle解放と名前確認に失敗した場合は、到達段階と確認できなかったentryをエラーへ含める。Win32 5は複数の理由で返り得るため番号から原因を決めず、`ambiguous`として扱い、消失や完了を推測しない。
- OSの列挙や`GetFinalPathNameByHandleW`が返した名前は、外部入力用の名前規則（末尾のピリオド・空白、`<>"|`の拒否など）ではなく`platform::windows::path::fixed_absolute`（区切り・コロン・NUL・空成分・`.`/`..`だけを拒否）で検査し、`\\?\`形の完全一致で開く。利用者が指定するrootと祖先の解決先には、`normalize_paths`・`path::resolve`が従来の外部入力用の規則を改めて課す。不正なサロゲートを含む名前は文字列へ復号できないため、列挙の時点で拒否する。
- 大文字と小文字を区別するフォルダーを含むツリーは、名前を完全一致で照合して削除する。詳細は[Windowsのファイル・フォルダー削除](windows-file-deletion.md#大文字と小文字を区別するフォルダー)を参照する。

## 8.3名とパス検査

- Shellが削除元を8.3短縮名で返した場合、非reparseの対象だけを`platform::windows::path::resolve`で解決し、入力の正規名と大小文字を含め完全一致なら受理する。親・元実体・属性の再照合も続け、File IDの一致だけには緩和しない。FileFailure通知の照合にも並べて使うが、通知の物理パスとの完全一致だけを認め、食い違えば結果不明へ倒す。
- パス検査で拒否する制御文字はNULとU+0001〜U+001Fに限る。DELとC1制御文字はWin32で正当な名前になり得る。

## 失敗診断

- `files::recordless`は失敗項目の`error`を組み立て、必要に応じて`platform::windows::diagnostics`へ保持元を照会する。再帰固定削除は`FailureEntry`で失敗箇所を保持する。結果の`path`と診断の`Target`は要求rootのまま、`Failure entry`に失敗entryの絶対パスを表示し、保持元の照会もそのentryを対象にする。
- 診断はRestart Managerの保持元の照会（`lock_holders`、上限8件）だけで、プロセス・スレッドの走査、起動元チェーン、ロード済みモジュールの診断は行わない。共有・ロック違反と削除元へのアクセス拒否で観測し、dry-runは照会しない。アクセス拒否だけで原因を断定しない。診断は失敗後の現在値で、診断不能でも元の結果を維持し、再試行やプロセス停止へ結び付けない。
- `error`の診断文は`Lock diagnostics observed: PID n (name); ...`・`Lock diagnostics: no current Restart Manager file user was identified.`・`Lock diagnostics unavailable ({reason}); ...`のいずれか。結果JSONのフィールドは変えない。Restart Managerは`\\?\`なしの名前で照会するため、外部入力用の規則（`path::absolute`）が拒否する名前（末尾のピリオド・空白など、Win32の名前変換で別の実体を指しうるもの）では照会せず、照会しなかったことを診断に注記する。照会方法は[連携手順](../integration.md#使用中のファイルと同時実行)を参照する。
