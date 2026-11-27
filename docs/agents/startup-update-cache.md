# 起動時更新のstageとcache

[起動時自動更新](../design/startup-update.md)のstage・state・容量を変更する前に読む。

## 容量

- 更新用cacheは、レジストリ復元領域とは別に合計2 GiBを上限とする。公開ZIP・stage・製品slot・固定candidate/previous・保全した異常世代・ディレクトリのADS・更新管理ファイルを数え、確保前と完了後に検査する。予算不足を自動削除で回避しない。
- slotはcache専用で、実行・移動・削除しない。正規hash・長さ・単一linkを同じ排他handleで確認し、通常streamだけをin-place更新する。候補へはそのhandleの通常streamだけをCreateNewコピーする。
- stateが書込み前に記録した名前の`writing`のZIP・slotは、単一link・ADSなしで長さが書込み予定以下の場合に限り、同じ名前（slotは同じgeneration）で先頭から上書きする。記録のファイルが失われていれば同じ名前で作り直し、slotは必ず書き直す。記録のないもの・記録と異なるもの（内容が変わった`ready`、記録のない`package.zip`、ADSありなど）は上書きせず保持して別名を使う。
- stateの公開は、共有違反（32）・置換不可（1175）だけを短い間隔で再試行する。公開できなければ、File ID・単一link・ADSなし・内容を照合できた一時ファイルだけを同じhandleで削除し、結果不明の失敗（1176・1177など）では新stateの唯一の写しとして保持する。
- インストーラーは`phase`が`idle`以外なら、製品・更新状態を変えず導入を拒否する。launcherは、更新準備のCLIが拒否したら標準出力の`error`本文を延期の文言へ含め、恒久的な拒否と一時的な延期を区別する。

## 適用済みstageの再利用

- stageは再帰削除せず、完了した世代の正規製品とmetadataをhashと実体で照合して主streamだけを再利用する。stageがあるだけで次回更新を止めない。
- 所有は、stateが記録したstage自身の`source-info.json`のhashとcommit、全製品・補助製品のhash、所有印の内容、previous来歴のcommitと原本の一致で確認する。導入済み来歴との一致は求めないため、手動導入で来歴が変わっても止まらない。旧来歴は、stateの記録hashと一致した`source-info.json`（stage側、次に導入済み側）だけを使う。
- 未切替の候補を同じcommitで再開するとき、手動導入で導入済み来歴が変わっていれば、導入mutex下で基準hashを記録し直して警告し、切替時に再照合する。
- `stage_cleanup: pending`はstate所有の恒久cacheがある状態を表す。照合するのは固定名とstate記録の名前だけで、未知の項目は変更せず容量に含めて保持する。未確定の切替・移行は先に同じ候補で再開する。

## 未適用stageの基準の作り直し

- 切替前のidleで、候補実行・移行・登録確定・rotation・補助製品の置換がない未適用stageは、取得失敗・中断・`prior_*`付き・`cacheBaseline`付きのどの状態からでも、基準を作り直して更新を続ける。起点は導入済み来歴ではなくstage自身の記録である。
- 照合するのは書込み対象の固定14パス（owner・`source-info.json`・3製品・9補助製品）だけである。現物のhashが、旧基準（`cacheBaseline`、なければ`prior_*`から内容で確認できた来歴、新品なら不存在）、置き換わる候補（認証済みhash・長さと一致するZIPの製品表と`source-info.json`）、進行中の`stage_write`のold/newのいずれかに一致する場合だけ認める。
- 認めた現物hash（不存在は空文字）を、照合と同じ読取りから`cacheBaseline`へ先に固定してからownerを切り替え、中断時は同じ基準で再開する。記録のない名前・どれにも一致しない内容・書込み途中の現物・ADS・リンク・所有印の不一致は、変更せず保持して拒否する。
- `prior_*`・補助製品の退避hash・slot・ZIPの名前と状態は引き継ぎ、`cacheBaseline`と共存できる。`prior_*`が完全であることだけを求め、孤立した`prior_*`は拒否する。同じcommitの来歴hashの一致は求めない（同commitのreleaseがasset差し替えで再公開されると、一致を求めて次のreleaseでstateを書けず停止するため）。
- `prior_previous_info_sha256`は、準備の中断でprevious来歴だけが先に書かれていた場合に限り、記録済みの旧hashまたは準備時の導入済みhashと一致した現物のhashへ更新する。`cacheBaseline`は`phase`が`switching`へ移る書込みで消す（候補が未適用の期間に限る）。この基準はstage主streamの更新だけに使い、previousへの退避と製品rotationは現在のinstalled来歴を基準にする。
