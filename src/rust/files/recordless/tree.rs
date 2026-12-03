//! ツリーの捕捉（パス1）と永久削除（パス2）。
//!
//! 全entryを、保持した親handleからの相対openで1回ずつ開く（open回数はentry数に比例する）。
//! 開いたhandleは共有READだけで保持するため、削除まで他者は改名・削除・書込みができない。

use super::*;

/// 捕捉した1つのentryと、削除まで保持するhandle。
pub(super) struct TreeEntry {
    pub(super) path: PathBuf,
    pub(super) handle: PinnedFile,
    pub(super) identity: FileIdentity,
    pub(super) children: Vec<String>,
}
/// 中へ降りて列挙できるフォルダーか。リンク（ジャンクション・シンボリックリンク）は降りない。
fn is_listable(attributes: u32) -> bool {
    attributes & FILE_ATTRIBUTE_DIRECTORY != 0 && attributes & FILE_ATTRIBUTE_REPARSE_POINT == 0
}
fn delete_access(attributes: u32) -> u32 {
    DELETE
        | FILE_READ_ATTRIBUTES
        | if is_listable(attributes) {
            FILE_LIST_DIRECTORY
        } else {
            0
        }
}
pub(super) fn permanent_delete(
    ctx: &DeleteContext,
    root: &mut Prepared,
    recursive: bool,
    setting: Option<&ImmediateDeleteSetting>,
    started: &mut bool,
) -> Result<()> {
    check_target(ctx.config, &root.path, root.identity.is_directory())?;
    let parent = root
        .parents
        .handles
        .last()
        .ok_or_else(|| anyhow::anyhow!("Missing fixed parent"))?;
    let current_parent = parent.identity()?;
    if !root.parent_identity.same_object(&current_parent)
        || root.parent_identity.attributes != current_parent.attributes
    {
        bail!("Permanent delete parent identity changed");
    }
    let mut tree = capture_tree(&root.path, &root.identity, recursive)?;
    ctx.probe.at(Phase::PermanentAfterCapture, &root.path)?;
    // パス2: 後順（子が親より前）。各handleは自分の削除の直前まで保持する。
    while let Some(entry) = tree.pop() {
        let is_root = tree.is_empty();
        if is_root {
            // 旧来の削除（FAT等でPOSIX削除を断られた場合）は最後のhandleが閉じるまで名前が残るため、
            // 消失確認の前に観測用handleを閉じる。rootの固定はcaptureで開いたentry.handleが担う。
            root.original.take();
        }
        delete_entry(ctx, entry, is_root, setting, &root.path, started)?;
    }
    Ok(())
}
/// 1つのentryを削除する。失敗は`FailureEntry`で失敗したentryを示す。
fn delete_entry(
    ctx: &DeleteContext,
    entry: TreeEntry,
    is_root: bool,
    setting: Option<&ImmediateDeleteSetting>,
    root_path: &Path,
    started: &mut bool,
) -> Result<()> {
    let failure_path = entry.path.clone();
    (|| -> Result<()> {
        if is_listable(entry.identity.attributes) {
            ensure_empty(&entry)?;
        }
        if let Some(setting) = setting {
            setting.revalidate(root_path)?;
        }
        if is_root {
            // 子は保持した親handleの下で開いており、名前の固定はhandleが担う。rootだけパスで照合する。
            entry.handle.verify_named()?;
        }
        ctx.probe.at(Phase::PermanentChildPinned, &entry.path)?;
        let actual = entry.handle.identity()?;
        *started = true;
        security::delete_permanent_fixed(
            entry.handle.raw(),
            actual.attributes & FILE_ATTRIBUTE_READONLY != 0,
        )?;
        drop(entry.handle);
        if is_root {
            verify_permanent_absence(&entry.path)?;
        }
        ctx.probe.at(Phase::PermanentChildFinished, &entry.path)?;
        Ok(())
    })()
    .map_err(|error| {
        if error.downcast_ref::<FailureEntry>().is_some() {
            error
        } else {
            error.context(FailureEntry(failure_path))
        }
    })
}
/// フォルダーが空であることを確かめる。空でなければ、そのときだけ列挙して残った名前を示す。
fn ensure_empty(entry: &TreeEntry) -> Result<()> {
    if native::directory_is_empty(entry.handle.raw())? {
        return Ok(());
    }
    let remaining = native::directory_names(entry.handle.raw()).unwrap_or_default();
    let error = anyhow::anyhow!("Directory membership changed or child deletion is not confirmed");
    Err(match remaining.first() {
        Some(name) => error.context(FailureEntry(entry.path.join(name))),
        None => error,
    })
}
pub(super) fn verify_permanent_absence(path: &Path) -> Result<()> {
    (||->Result<()>{if inspect(path)?.is_some(){bail!("The source name is still present");}Ok(())})().with_context(||format!("Windows accepted a deletion request for the previously fixed object. Verification after Prunlet closed its deletion handle failed for entry {}",path.display()))
}
/// `root_path`以下を前順（親が子より前）で捕捉する。
///
/// rootはパスで開き、`expected`（呼出側が固定した実体）と最終パスまで照合する。祖先はこの関数の間だけ
/// `pin_directories`で固定する。以降の子は、列挙したフォルダー自身のhandleから`open_relative`で開き、
/// 列挙値のFile ID・属性・reparse tagと照合する。再帰はヒープ上のスタックで行い、
/// 同時に開くhandleはentry数に比例する。リンクはリンク自体を開き、中へ降りない。
pub(super) fn capture_tree(
    root_path: &Path,
    expected: &FileIdentity,
    recursive: bool,
) -> Result<Vec<TreeEntry>> {
    let _parents = path::pin_directories(
        root_path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Missing parent"))?,
    )?;
    let handle = PinnedFile::open(root_path, delete_access(expected.attributes), 1)?;
    verify_handle(&handle, root_path, expected)?;
    kind(expected)?;
    let mut tree = vec![TreeEntry {
        path: root_path.to_owned(),
        identity: handle.identity()?,
        handle,
        children: vec![],
    }];
    let mut stack = Vec::new();
    if let Some(entries) = list_children(&mut tree[0], recursive)? {
        stack.push((0, entries));
    }
    while let Some((index, entries)) = stack.last_mut() {
        let Some(entry) = entries.next() else {
            stack.pop();
            continue;
        };
        let index = *index;
        let child_path = tree[index].path.join(&entry.name);
        let next = capture_child(&tree[index], &entry)
            .and_then(|child| {
                tree.push(child);
                let last = tree.len() - 1;
                Ok(list_children(&mut tree[last], recursive)?.map(|entries| (last, entries)))
            })
            // 最深の失敗entryを保持し、要求rootのDTOは変更しない。
            .map_err(|error| error.context(FailureEntry(child_path)))?;
        stack.extend(next);
    }
    Ok(tree)
}
/// 降りられるフォルダーなら子を列挙して`children`へ記録し、走査用の列を返す。
/// `entry`のhandleが列挙を終えるまで、このフォルダーの名前は固定されている。
fn list_children(
    entry: &mut TreeEntry,
    recursive: bool,
) -> Result<Option<std::vec::IntoIter<native::DirectoryEntry>>> {
    if !is_listable(entry.identity.attributes) {
        return Ok(None);
    }
    let entries = native::directory_entries(entry.handle.raw())?;
    if !recursive && !entries.is_empty() {
        bail!("Nonempty directories require explicit recursive deletion");
    }
    // 削除対象のツリーでは、大文字小文字を区別するフォルダーを拒否しない。子は列挙した正確な名前から
    // 完全一致で開くため、区別フォルダーでも安全性は保たれる。
    entry.children = entries.iter().map(|e| e.name.clone()).collect();
    entry.children.sort();
    Ok(Some(entries.into_iter()))
}
/// 親の下の子を相対openで開き、列挙値と照合して`TreeEntry`にする。
fn capture_child(parent: &TreeEntry, entry: &native::DirectoryEntry) -> Result<TreeEntry> {
    let dir = entry.attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
    let handle = native::relative::open_relative(
        &parent.handle,
        &entry.name,
        delete_access(entry.attributes),
        FILE_SHARE_READ,
        dir,
    )?;
    let id = handle.identity()?;
    verify_enumerated_child(&id, parent.identity.volume, entry).with_context(|| {
        format!(
            "Cannot capture directory entry baseline '{}'",
            handle.path.display()
        )
    })?;
    kind(&id)?;
    Ok(TreeEntry {
        path: handle.path.clone(),
        identity: id,
        handle,
        children: vec![],
    })
}
// 列挙値のFile ID・属性・reparse tagと、開いた実体を照合する。時刻は照合しない
// （共有READで保持したhandleは、他者が書込み・reparseの変更をできないため）。
pub(super) fn verify_enumerated_child(
    actual: &FileIdentity,
    volume: u64,
    entry: &native::DirectoryEntry,
) -> Result<()> {
    if actual.volume != volume
        || actual.id != entry.id
        || actual.attributes != entry.attributes
        || actual.reparse_tag != entry.reparse_tag
    {
        bail!(
            "Enumerated directory child identity, attributes or type changed before baseline capture. Baseline[volume={volume:016X},id={},attributes={:08X},tag={:08X}] Actual[volume={:016X},id={},attributes={:08X},tag={:08X}]",
            hex::encode_upper(entry.id),
            entry.attributes,
            entry.reparse_tag,
            actual.volume,
            hex::encode_upper(actual.id),
            actual.attributes,
            actual.reparse_tag
        );
    }
    Ok(())
}
