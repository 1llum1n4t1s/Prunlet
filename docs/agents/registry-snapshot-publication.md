# レジストリ記録の公開と整理

[削除と復元の設計](../design/registry-delete-restore.md)の保存処理を変更する前に読む。公開は`registry::storage`が担当する。

## 非公開ACLと保全順序

- schema 5の原文bytes・操作ディレクトリ・metadata・ロックは、作成の最初からOwnerを現在のユーザーSID、アクセス主体を現在のユーザーSIDとSYSTEMだけとするprotected DACLで作る。後からACLを締めない。読取り・復元・整理でもACLを検証し、改変を検出した記録は処理せず保持する。
- 削除は、先にトランザクションへstageし、外部には元データが見える状態で、保持した非トランザクションHKEYからsnapshotを取る。snapshot先読みの順へ戻さない（その間の外部書込みが失われる）。先行stage後の外部書込みは受理され得るが、競合したcommitは失敗して元対象を保全する。KTM非対応時の非トランザクション削除はしない。
- キーACLは`BACKUP_SECURITY_INFORMATION`（0x10000）で取得する。0xFではMandatory Label ACEが欠落する。完全なキーACL取得の`SeSecurityPrivilege`は、トークンにある場合だけ一時有効化する。値に独立ACLはなく、親ACLを変更しない。
- 復元は完全な記述子で全キーを作成してから、必要なauto-inherited bitだけを要求するsetterを適用し、同じ取得方法で再読して生bytesを完全一致で比べる。親のsetterを子の作成前に適用すると、SACL実体がない子のbitが失われる。比較を緩めず、保持できなければロールバックする。

## 公開の手順

- snapshotは容量予約に使った確定済みUTF-8 bytesを公開にも使う。manifestとreceiptは既存ownerの作成時刻を反映してからJSON化する。
- 空のpendingを作り、親と本文のidentity・公開先名・長さ・hashを結ぶ所有予約をflushしてから本文を書き、flush・検証後に同じhandleで正式名へrenameする。未公開本文を正式receiptへ昇格してcommit結果を推測しない。予約した完全bytesと既存prefixが一致する場合だけ書込みを再開できる。
- 公開済み本文を確認できれば所有予約を清掃できるが、pendingと正式名の共存・所有不明・改変は保全する。rename後の予約削除失敗は公開の成否を変えずwarningとし、残った予約は読取り時に本文照合つきで受理され後続のcleanupが整理する。
- commit直前に残る予約を`verify_reservations`で全て検証し、できなければcommit前に止める（intent公開後なら`ambiguous`）。外部が予約を共有READなしで保持する場合は安全側に止まり、解放後に`registry-reconcile`で確認する。

## 未commitの分類と整理

- 正式intentの公開前に止まった記録は、正式receiptがないため`not_committed`とする。現在のキーの有無からcommitを推測せず、restoreは拒否する。snapshotは既知容量に数えて削除を止めず、`purge --apply`と保持期限・予算の整理対象にする。purgeはreceipt・terminalを作らず、固定handle経路でsnapshot・manifest・lock・ディレクトリを消す。
- 正式manifestの公開前の記録は、snapshotの所有予約の長さ（予約がなければ実サイズ）を容量に数えて本文を保全し、lockだけの記録だけを整理する。receiptの予約や未知memberを持つ記録は容量不明として保全する。
- 正式intentの公開後の失敗は`ambiguous`とし、`purge`で除去できるとは案内しない。complete公開後の失敗は完了済みと示す。delete・restoreの失敗時warningは、保存済みの記録を読み直して正式manifest・intent・completeの有無で決める（分類だけに使い、`not_committed`へ戻さない）。
- purge intentがありsnapshotもcomplete receiptもない記録は、`maintain --apply`が共通ロックの排他下でpurge completeを公開して閉じる。走査は1件の名前確認の失敗でmaintain全体を止めず、その項目を容量不明のwarningとして保全する。
- 確認記録（`<id>.registry-acknowledgement.json`、`registry-acknowledge`）は、記録の全memberを束縛する本文を決定的に保つ（時刻・乱数を入れず、dry-runと公開が同じ本文になる）。中断したpendingの再公開は、同じ記録から本文を再構成して既存prefixとの一致を検証する。束縛が一致する間は記録を凍結し、cleanup・消費・discard・terminal化をしない。restore・purge・scanの入口で確認記録の有無を先に調べて守り、壊れた確認記録も保全のため拒否する。束縛が崩れたら元の止まりへ戻し、記録と確認記録を変更しない（戻すのは`registry-acknowledge`の再実行で、止まったままなら束縛し直し、確定済みなら`storage::remove`で確認記録だけを取り除く）。長さ0を許す確認memberは`operation.lock`とpending本文（公開中に止まった予約ありの空pendingを含む）だけである。対象は`ambiguous`と所有予約のない`.registry-pending-`本文に限り、予約ファイルの破損・空、改変の疑い、その他の読めない理由へ広げない。
- 消費するmetadataの削除はPOSIX削除を先に要求する。非対応のファイルシステムだけが従来の削除設定へ戻る。`storage-migration-v1.json`が空・途中終了なら`migration_required:`として`migrate --apply`を示す。
