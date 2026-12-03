//! 大文字と小文字を区別するフォルダーの単体テスト。

use super::*;

/// 空のdirectoryへ大文字小文字を区別する属性を付け、付いたことを読み直す。付けられなければ失敗にする。
pub(super) fn set_case_sensitive(path: &Path) -> Result<()> {
    const CASE_SENSITIVE_DIR: u32 = 1;
    let handle = PinnedFile::open(path, FILE_WRITE_ATTRIBUTES | FILE_READ_ATTRIBUTES, 7)?;
    let flags = CASE_SENSITIVE_DIR;
    let ok = unsafe {
        SetFileInformationByHandle(
            handle.raw(),
            FileCaseSensitiveInfo,
            (&flags as *const u32).cast(),
            4,
        )
    };
    anyhow::ensure!(
        ok != 0,
        "Could not enable case sensitivity on {}: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
    let mut actual = 0u32;
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle.raw(),
            FileCaseSensitiveInfo,
            (&mut actual as *mut u32).cast(),
            4,
        )
    };
    anyhow::ensure!(
        ok != 0 && actual & CASE_SENSITIVE_DIR != 0,
        "Case sensitivity was not applied to {}",
        path.display()
    );
    Ok(())
}
/// 区別ありの`parent`の下に、`Case.txt`/`case.txt`と`Sub`/`sub`（中も区別あり）を持つ`Root`を作る。
/// 大小違いの兄弟`root`（中にファイル1つ）も同じ親に作る。`Root`の操作で取り違えないことの確認用。
pub(super) fn case_sensitive_tree(label: &str) -> Result<(PathBuf, PathBuf, PathBuf)> {
    let base = fixture(label)?;
    let parent = base.join("cs");
    std::fs::create_dir(&parent)?;
    set_case_sensitive(&parent)?;
    let lower = parent.join("root");
    std::fs::create_dir(&lower)?;
    set_case_sensitive(&lower)?;
    std::fs::write(lower.join("lower.txt"), b"lower sibling")?;
    let root = parent.join("Root");
    std::fs::create_dir(&root)?;
    set_case_sensitive(&root)?;
    std::fs::write(root.join("Case.txt"), b"upper")?;
    std::fs::write(root.join("case.txt"), b"lower")?;
    for (name, content) in [("Sub", b"S".as_slice()), ("sub", b"s".as_slice())] {
        let sub = root.join(name);
        std::fs::create_dir(&sub)?;
        set_case_sensitive(&sub)?;
        std::fs::write(sub.join("inner.txt"), content)?;
    }
    Ok((base, parent, root))
}
/// 大小違いの兄弟`root`の実体を記録する。
pub(super) fn lower_sibling_identity(parent: &Path) -> Result<FileIdentity> {
    PinnedFile::open(&parent.join("root"), FILE_READ_ATTRIBUTES, 7)?.identity()
}
/// 兄弟`root`が、記録した実体のまま中身も変わっていないことを確かめる。
pub(super) fn assert_lower_sibling_untouched(parent: &Path, before: &FileIdentity) -> Result<()> {
    let after = lower_sibling_identity(parent)?;
    assert!(before.same_object(&after));
    assert_eq!(
        std::fs::read(parent.join("root").join("lower.txt"))?,
        b"lower sibling"
    );
    Ok(())
}
#[test]
fn case_sensitive_capture_keeps_case_variant_children() -> Result<()> {
    let (base, parent, root) = case_sensitive_tree("cs-capture")?;
    let _cleanup = Cleanup(base);
    let tree = capture(&root)?;
    assert_eq!(tree.len(), 7);
    let lower = lower_sibling_identity(&parent)?;
    assert!(tree.iter().all(|entry| !entry.identity.same_object(&lower)));
    assert_eq!(tree[0].children, ["Case.txt", "Sub", "case.txt", "sub"]);
    let mut ids = BTreeSet::new();
    for entry in &tree {
        assert!(ids.insert((entry.identity.volume, entry.identity.id)));
    }
    for name in ["Case.txt", "Sub", "case.txt", "sub"] {
        assert!(tree.iter().any(|entry| entry.path == root.join(name)));
    }
    Ok(())
}
/// 区別なしのmetadataと設定を作る（metadataを区別ありにするのは、そのテストだけ）。
pub(super) fn case_sensitive_config(base: &Path) -> Result<Config> {
    let metadata = base.join("metadata");
    std::fs::create_dir(&metadata)?;
    Ok(Config {
        path: base.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    })
}
#[test]
fn permanent_delete_removes_case_sensitive_tree_with_variants() -> Result<()> {
    let (base, parent, root) = case_sensitive_tree("cs-permanent")?;
    let _cleanup = Cleanup(base.clone());
    let sibling = parent.join("Target");
    std::fs::create_dir(&sibling)?;
    std::fs::write(sibling.join("keep.txt"), b"keep")?;
    let config = case_sensitive_config(&base)?;
    let lower = lower_sibling_identity(&parent)?;
    let mut prepared = prepare(&config, &root, true)?
        .ok_or_else(|| anyhow::anyhow!("Missing case-sensitive fixture root"))?;
    prepared.root.take();
    let mut started = false;
    permanent_delete_probed(&config, &mut prepared, true, &mut started, &NoProbe)?;
    assert!(started);
    assert!(!root.exists());
    assert_eq!(std::fs::read(sibling.join("keep.txt"))?, b"keep");
    assert_lower_sibling_untouched(&parent, &lower)?;
    Ok(())
}
#[test]
fn permanent_delete_preserves_case_variant_added_after_capture() -> Result<()> {
    let (base, _parent, root) = case_sensitive_tree("cs-added")?;
    let _cleanup = Cleanup(base.clone());
    let config = case_sensitive_config(&base)?;
    let mut prepared = prepare(&config, &root, true)?
        .ok_or_else(|| anyhow::anyhow!("Missing case-sensitive fixture root"))?;
    prepared.root.take();
    let added = root.join("CASE.TXT");
    let added_copy = added.clone();
    let injected = probe(move |phase, _| {
        if phase != Phase::PermanentAfterCapture {
            return Ok(());
        }
        std::fs::write(&added_copy, b"added after capture")?;
        Ok(())
    });
    let mut started = false;
    let outcome = permanent_delete_probed(&config, &mut prepared, true, &mut started, &injected);
    let error = outcome.expect_err("A variant added after capture must stop deletion");
    assert!(
        format!("{error:#}").contains("Directory membership changed"),
        "{error:#}"
    );
    assert!(started);
    assert_eq!(std::fs::read(&added)?, b"added after capture");
    Ok(())
}
#[test]
fn coordination_still_rejects_case_sensitive_metadata_directory() -> Result<()> {
    let base = fixture("cs-metadata")?;
    let _cleanup = Cleanup(base.clone());
    let config = case_sensitive_config(&base)?;
    let metadata = base.join("metadata");
    set_case_sensitive(&metadata)?;
    let error = coordination::acquire(&config, None, None)
        .err()
        .ok_or_else(|| anyhow::anyhow!("Case-sensitive metadata must be rejected"))?;
    assert!(
        format!("{error:#}").contains("Case-sensitive directory is not supported"),
        "{error:#}"
    );
    assert!(!metadata.join("maintenance.lock").exists());
    Ok(())
}
