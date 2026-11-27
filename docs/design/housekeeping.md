## 更新・導入後の一時物の自動整理

`src/rust/housekeeping.rs`（Windows）が、定期保守`maintain`（`--apply`で削除、無指定は`housekeeping.planned`に計画だけを返す）の末尾で、更新・導入が残した自アプリの一時物を整理する。レジストリの共通ロックを解放した後に実行し、削除は通常のファイル削除と同じCore（ゴミ箱経由・操作記録なし）へ渡す。独自の永久削除・退避は持たない。失敗・拒否・結果不明は`housekeeping.failures`へ記録するだけで再送せず、`maintain`の成否・終了コードに影響させない（レジストリ側が未準備で失敗した場合も整理は行い、元のエラーを返す）。1回の削除は64件までで、残りは次回へ回す。実行契機は毎日・ログオン時の保守タスクで、独自の状態ファイルは持たない。

- `<configのフォルダー>\.prunlet-mcp-generations`: 旧設計（77c535bで追加、d121fd3で廃止）の世代キャッシュで、現行コードは作成も参照もしない。直下の所有印`.prunlet-mcp-owner.json`（product・purpose・schema・`installationRoot`がこの導入と一致）を照合でき、配下から動くプロセスがおらず（列挙できなければ使用中扱い）、中身の最終更新から24時間を過ぎている場合だけ対象にする。
- `<configのフォルダー>\.prunlet-update-state.<32桁hex>.pending`: 状態が`idle`で読め、公開済みの状態より古く、30日を過ぎたものだけ。更新が途中の間や状態を確認できない間は、新しい状態の唯一の写しの可能性があるため残す。
- `%LOCALAPPDATA%\Prunlet\Backups\install-<guid>`・`integration-<yyyyMMdd>-<HHmmss>`: 種別ごとに新しい方から3件と、30日以内のものを残す。中身の所有印も照合し、`install-*`は`backup-info.json`の`purpose`と`installDirectory`（この導入先と一致）、`integration-*`は直下が退避記録（`<32桁hex>.json`に`target`・`restore`・`retention`の定型文）と退避した写し（`*.<32桁hex>.bak`）だけであることを確かめる。別の導入先の退避、印のないもの、他のファイルを含むものは名前が合っても残す。configが管理済み導入のもの（`source-info.json`がある、または`%LOCALAPPDATA%\Prunlet`直下）と確認できる場合だけ扱い、検証用fixtureのconfigでは利用者のBackupsに触れない。`agent-instructions-*`など他の名前は対象外。

どの対象も、名前の完全一致・通常のフォルダー/ファイル（reparse pointは除外）に限り、`backupDirectory`の祖先・配下と重なるものは除外する。更新のstage・slotと旧`previous`など更新が所有する固定cacheは対象にしない。
