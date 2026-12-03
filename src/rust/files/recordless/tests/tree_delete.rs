//! 2パスの木削除（捕捉と削除）の単体テスト。

use super::*;

/// `root`を、実体を固定してから捕捉する。
pub(super) fn capture(root: &Path) -> Result<Vec<TreeEntry>> {
    let expected = PinnedFile::open(root, FILE_READ_ATTRIBUTES, 7)?.identity()?;
    capture_tree(root, &expected, true)
}
/// 破棄時にfixtureを木削除の仕組みで消す。テストが作ったfixtureをTemp直下に残さない。
/// テスト本体が保持するhandleより後に破棄されるよう、最初に宣言する。
pub(super) struct Cleanup(pub(super) PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let removed = capture(&self.0).and_then(|mut tree| {
            while let Some(entry) = tree.pop() {
                security::delete_permanent_fixed(entry.handle.raw(), true)?;
            }
            Ok(())
        });
        if let Err(error) = removed {
            eprintln!("Fixture cleanup failed for {}: {error:#}", self.0.display());
        }
    }
}
/// `root`を、`prepare`した固定handleから永久削除する。
fn delete_root(base: &Path, root: &Path) -> Result<()> {
    let config = case_sensitive_config(base)?;
    let mut prepared = prepare(&config, root, true)?
        .ok_or_else(|| anyhow::anyhow!("Missing tree fixture root"))?;
    prepared.root.take();
    let mut started = false;
    permanent_delete_probed(&config, &mut prepared, true, &mut started, &NoProbe)?;
    assert!(started);
    Ok(())
}
#[test]
fn deep_capture_opens_each_entry_once() -> Result<()> {
    const DEPTH: usize = 64;
    let base = fixture("deep-capture")?;
    let _cleanup = Cleanup(base.clone());
    let root = base.join("root");
    let mut leaf = verbatim(&root);
    std::fs::create_dir(&leaf)?;
    for _ in 0..DEPTH {
        leaf.push("d");
        std::fs::create_dir(&leaf)?;
    }
    std::fs::write(leaf.join("leaf.txt"), b"leaf")?;
    let expected = PinnedFile::open(&root, FILE_READ_ATTRIBUTES, 7)?.identity()?;
    let ancestors = path::components(&root)?.len();
    let live = native::handle_count::reset_peak();
    let opened = native::handle_count::total_opened();
    let tree = capture_tree(&root, &expected, true)?;
    assert_eq!(tree.len(), DEPTH + 2);
    // open回数はentry数に比例する（entryごとに1回と、rootの祖先の固定だけ）。深さの二乗にならない。
    let opens = native::handle_count::total_opened() - opened;
    eprintln!("deep capture: entries={} opens={opens}", tree.len());
    assert!(opens <= tree.len() + ancestors + 2, "opens {opens}");
    let peak = native::handle_count::peak() - live;
    assert!(peak <= tree.len() + ancestors + 2, "peak handles {peak}");
    drop(tree);
    // 同じ深いツリーを永久削除の経路で消す。open回数は捕捉と削除でentry数の定数倍に収まる。
    let config = case_sensitive_config(&base)?;
    let mut prepared = prepare(&config, &root, true)?
        .ok_or_else(|| anyhow::anyhow!("Missing deep fixture root"))?;
    prepared.root.take();
    let opened = native::handle_count::total_opened();
    let mut started = false;
    permanent_delete_probed(&config, &mut prepared, true, &mut started, &NoProbe)?;
    let opens = native::handle_count::total_opened() - opened;
    eprintln!("deep permanent delete: entries={} opens={opens}", DEPTH + 2);
    // 捕捉分に加え、対象の検査・祖先の固定など深さに依存しない一定量が乗る。深さの二乗なら2000を超える。
    assert!(
        opens <= 2 * (DEPTH + 2) + 8 * ancestors + 16,
        "opens {opens}"
    );
    assert!(!root.exists());
    Ok(())
}
#[test]
fn junction_is_deleted_without_descending() -> Result<()> {
    let base = fixture("tree-junction")?;
    let _cleanup = Cleanup(base.clone());
    let outside = base.join("outside");
    let root = base.join("root");
    std::fs::create_dir(&outside)?;
    std::fs::create_dir(&root)?;
    std::fs::write(outside.join("keep.txt"), b"keep")?;
    std::fs::write(root.join("plain.txt"), b"plain")?;
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(root.join("link"))
        .arg(&outside)
        .output()?;
    anyhow::ensure!(status.status.success(), "mklink /J failed");
    let tree = capture(&root)?;
    // link自体だけを捕捉し、中（keep.txt）は捕捉しない。
    assert_eq!(tree.len(), 3);
    let link = tree
        .iter()
        .find(|entry| entry.path == root.join("link"))
        .ok_or_else(|| anyhow::anyhow!("Missing junction entry"))?;
    assert!(link.identity.is_reparse() && link.children.is_empty());
    drop(tree);
    delete_root(&base, &root)?;
    assert!(!root.exists());
    assert_eq!(std::fs::read(outside.join("keep.txt"))?, b"keep");
    Ok(())
}
#[test]
fn reserved_device_names_are_deleted_by_relative_open() -> Result<()> {
    let base = fixture("tree-reserved")?;
    let _cleanup = Cleanup(base.clone());
    let root = base.join("root");
    std::fs::create_dir(&root)?;
    for name in ["aux", "CON.txt", "nul."] {
        std::fs::write(verbatim(&root.join(name)), b"reserved")?;
    }
    let tree = capture(&root)?;
    assert_eq!(tree.len(), 4);
    assert_eq!(tree[0].children, ["CON.txt", "aux", "nul."]);
    drop(tree);
    delete_root(&base, &root)?;
    assert!(!verbatim(&root).exists());
    Ok(())
}
