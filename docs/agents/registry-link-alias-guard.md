# レジストリのリンクとClasses aliasの扱い

[削除と復元の設計](../design/registry-delete-restore.md)の対象判定とリンク検査を変更する前に読む。

## 通常keyの証明

- REG_LINK型の値の欠落だけを通常keyの証明にしない。通常のnative openは`OBJ_DONT_REPARSE`を指定し、保持rawリンクからの相対参照も再解析を拒否する。
- 既知alias以外の全segment・解決先SID_Classes・再帰列挙の子は、同じview・transactionで`OBJ_DONT_REPARSE`かつ`OBJ_OPENLINK`なしでも開き、raw keyとのnative名一致とREG_LINK値がないことを確認する。得た通常keyのhandleを以降の探索・snapshot・変更の正本にし、古いraw handleへ戻さない。
- raw keyが存在するのに通常keyとして開けない場合（値を失った実リンクなど）は、不存在の成功扱いにせず停止する。未知のリンクを追う確認はしない。

## 実効ユーザーのClasses alias

- 例外は実効ユーザーの`HKCU\Software\Classes`（同じSIDを明記したHKUも含む）が祖先にある要求だけである。native名、REG_LINK型、`\Registry\User\<実効SID>_Classes`のUTF-16生bytesの完全一致を検証し、その既知aliasだけ読み取り専用でOSに解決させ、期待する宛先のnative名と解決前後のalias bytesを照合する。
- REG_LINK値を持つ通常key、別ユーザー・任意の宛先・宛先側や下位のリンク、Classes自身への要求は拒否する。OS解決で得たhandleは変更に使わず、固定User anchorから宛先を1 segmentずつnofollowで開く。snapshotには要求の論理pathを保つ。

## aliasのwrite guard

- 読み取り接続だけでは最終確認後の外部更新と競合しないため、実削除と復元ではalias自身も同じtransactionへ空の相対名で接続し、元のREG_LINK値を同じ型・同じbytesでstageしてguardを得る。先にSetValue権限・transaction接続と宛先accessを確認し、stage後に非transactionの保持aliasから元bytesを再確認する。
- aliasと宛先のhandle・native名・bytesを保持してcommit前に再検証する。外部のalias更新が受理されてもcommitが競合で失敗し、対象変更とguardは一緒にrollbackされる。
- dry-runは同じ権限と接続を要求するが、書込みはstageしない。追加権限とcommitによるaliasのlast-write時刻変更の可能性をwarningsで知らせる。
- aliasの型・bytes・ACLは変えない。guardを設定できなければ停止し、ACL変更や非transaction操作へ切り替えない。
