//! Shell後の失敗の検証。

use super::*;

#[test]
fn native_post_shell_failure_keeps_every_item_result() -> Result<()> {
    let bin_root = native_recycle_root("native-post-shell")?;
    let _bin_cleanup = guard_if_created(&bin_root);
    post_shell_run(&bin_root, true)
}
/// 外部の検証スクリプトから呼ぶ入口。fixtureは報告の対象として残す。
pub(in crate::files::recordless) fn native_post_shell_at(bin_root: &Path) -> Result<()> {
    post_shell_run(bin_root, false)
}
/// `cleanup`が真なら、この関数が作ったfixtureを終了時に消す。
fn post_shell_run(bin_root: &Path, cleanup: bool) -> Result<()> {
    let metadata_root = fixture("post-shell-metadata")?;
    let _metadata_cleanup = cleanup.then(|| Cleanup(metadata_root.clone()));
    let metadata = metadata_root.join("metadata");
    std::fs::create_dir(&metadata)?;
    let _parents = path::pin_directories(bin_root)?;
    let root = bin_root.join(format!("post-shell-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&root)?;
    let _root_cleanup = cleanup.then(|| Cleanup(root.clone()));
    eprintln!("Retained native Shell fixture root: {}", root.display());
    let first = root.join("first.txt");
    let second = root.join("second.txt");
    std::fs::write(&first, b"first")?;
    std::fs::write(&second, b"second")?;
    if ImmediateDeleteSetting::capture(&first).is_some() {
        bail!("Post-Shell fault test requires the authorized recyclable C: fixture volume");
    }
    let config = Config {
        path: metadata_root.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    let lost = first.clone();
    let injected = probe(move |phase, path| {
        if phase == Phase::AfterShellVerification && path == lost {
            bail!("injected loss of post-Shell inspection");
        }
        Ok(())
    });
    let result = delete_probed(
        &config,
        &[first.clone(), second.clone()],
        false,
        false,
        &injected,
    )?;
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].status, "ambiguous");
    assert_eq!(result.items[1].status, "recycled");
    let error = result.items[0].error.as_deref().unwrap_or("");
    assert!(error.contains("injected loss"));
    assert!(error.contains("do not resend"));
    assert!(!first.exists() && !second.exists());
    Ok(())
}
