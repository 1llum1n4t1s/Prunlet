//! 取り外したドライブの互換復元設定の単体テスト。

use super::*;

/// 存在しないドライブ文字を返す。判定は本番と同じ`recovery_volume_absent`を使う。
pub(super) fn absent_drive_letter() -> char {
    ('D'..='Z')
        .rev()
        .find(|letter| recovery_volume_absent(&format!(r"{letter}:\Prunlet-Absent")))
        .expect("this host has no absent drive letter")
}

/// 取り外したドライブの互換復元設定が残っていても、無関係なボリューム上の削除は止めない。
/// 一方で、値が存在するボリューム上にありキーが別ボリュームを指す設定は従来どおり拒否する。
#[test]
fn absent_drive_recovery_setting_does_not_block_unrelated_targets() -> Result<()> {
    let root = fixture("absent-recovery-drive")?;
    let _cleanup = Cleanup(root.clone());
    let target = root.join("target.txt");
    std::fs::write(&target, b"unrelated target")?;
    let metadata = root.join("metadata");
    std::fs::create_dir(&metadata)?;
    let letter = absent_drive_letter();
    let mount = path::absolute(&native::volume_mount_root(&root)?)?;
    let make = |entries: &[(String, String)]| Config {
        path: root.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            volume_recovery_directories: entries.iter().cloned().collect(),
            ..Default::default()
        },
    };
    // 存在しないドライブだけの設定: 評価から除外され、保護対象の一覧にも入らず、警告が出る。
    let absent = make(&[(format!(r"{letter}:\"), format!(r"{letter}:\Recovery"))]);
    let roots = protected_roots(&absent, &target)?;
    assert!(
        roots
            .iter()
            .all(|r| !r.to_string_lossy().starts_with(&format!("{letter}:"))),
        "{roots:?}"
    );
    assert_eq!(absent_recovery_warnings(&absent).len(), 1);
    check_target(&absent, &target, false)?;
    // キーは存在するボリューム、値だけ存在しないドライブ: 値の保護は不要で除外される。
    let value_only = make(&[(
        mount.to_string_lossy().into_owned(),
        format!(r"{letter}:\Recovery"),
    )]);
    protected_roots(&value_only, &target)?;
    // 存在するボリューム上の値でキーが別ボリューム: 従来どおり検証失敗（保護を弱めない）。
    let mismatch = make(&[(
        format!(r"{letter}:\"),
        root.join("recovery").to_string_lossy().into_owned(),
    )]);
    let error = protected_roots(&mismatch, &target).unwrap_err().to_string();
    assert!(
        error.contains("must remain on its configured volume")
            || error.contains("could not be validated"),
        "{error}"
    );
    assert!(absent_recovery_warnings(&mismatch).is_empty());
    // 値が不正な形（ドライブ絶対パスでない）は不在とみなさず、従来どおり検証失敗にする。
    assert!(!recovery_volume_absent("relative\\path"));
    assert!(!recovery_volume_absent(r"\\server\share\x"));
    let malformed = make(&[(mount.to_string_lossy().into_owned(), "relative".into())]);
    assert!(protected_roots(&malformed, &target).is_err());
    Ok(())
}
