## macOSのファイル削除

CLIとstdio MCPの`delete_files`は同じTrash処理を使う。絶対UTF-8パスを受け取り、既知のOS別名を照合し、任意のシンボリックリンク祖先を拒否する。末尾のリンクはリンク自体を扱う。設定、配置ルート、metadata、互換の旧復元領域をパスと実体で保護し、対象の重複も拒否する。privateなmetadataの`maintenance.lock`で要求を直列化し、全対象の事前検査を終えてから入力順に処理する。dry-runは対象を移さず、`would_recycle`は事前検査の結果を示す。

同期処理は親と対象のFDを保持し、`recursive`を指定したフォルダーも最上位の項目を移す。子を個別に固定しないため、大きなツリーでも子の数に応じたFDを消費しない。対象1件ごとにFDを1つ使うため、削除前に`RLIMIT_NOFILE`のsoft limitをhard limit（`OPEN_MAX`と`kern.maxfilesperproc`以下）まで引き上げる。引き上げ後も使用中のFDと余裕64を除いた予算に収まらない要求は、何も変更せず全体を`failed`にし、分けて呼び直す方法を示す。`NSFileManager`にパスを渡す直前に実体を再照合し、返却されたTrashのパスが同じ実体を指し、元名の消失を確認できた場合に`recycled`を返す。OSへのパス指定と事前確認は一体の原子操作ではない。移動後の照合ができなければ`ambiguous`として後続対象を保全し、再送や永久削除への切替を行わない。`NSFileManager`がエラーを返した場合も、元の名前が移動前と同じ実体（device・inode・mode）のまま残っていると確認できたときだけ`failed`とし、元名が無い・別の実体・確認自体の失敗では`ambiguous`にする（Linuxの失敗後照合と同じ方針）。`ambiguous`は文言ではなく専用のエラー型で判定する。OSが復元と保持を管理し、Prunletのファイル操作記録は作らない。

待機キュー（`delete_files`の`action`・Mach IPCの常駐worker）は廃止した。使用中の対象は待たず、通常の削除が結果を返す。詳細は[廃止した待機キュー](delete-wait-queue.md)を参照する。
