//! 失敗の診断・報告の単体テスト。

use super::*;

#[test]
fn access_denial_diagnostic_preserves_native_code_and_uncertain_cause() {
    let error = anyhow::Error::new(std::io::Error::from_raw_os_error(5))
        .context("Verification after deletion handle closed failed");
    let text = diagnose_with(Path::new(r"D:\owned\pending.dat"), &error, false);
    for expected in [
        "native error 5",
        "HRESULT 0x80070005 (derived from Win32 error 5)",
        r#"Target: "D:\\owned\\pending.dat"."#,
        "error 5 alone does not identify the cause",
        "pending deletion",
        "No permissions or owner were changed",
        "Verification after deletion handle closed failed",
    ] {
        assert!(
            text.contains(expected),
            "Missing diagnostic {expected}: {text}"
        );
    }
    assert!(!text.contains("Current users"));
    assert!(!text.contains("0x80131620"));
    let child = Path::new(r"D:\owned\nested\fixture.dll");
    let nested_error = anyhow::Error::new(std::io::Error::from_raw_os_error(5))
        .context(FailureEntry(child.to_owned()));
    let nested = diagnose_with(Path::new(r"D:\owned"), &nested_error, false);
    assert!(nested.contains(r#"Target: "D:\\owned"."#));
    assert!(nested.contains(&format!(
        "Failure entry: {}",
        serde_json::json!(child.to_string_lossy())
    )));
    for (code, role, label) in [
        (0x80270021u32, "source", "COPYENGINE_E_ACCESS_DENIED_SRC"),
        (0x80270022, "destination", "COPYENGINE_E_ACCESS_DENIED_DEST"),
    ] {
        let error = anyhow::anyhow!(
            "Windows did not confirm recycling (HRESULT 0x{code:08X}); the operation was not retried"
        );
        let text = diagnose_with(Path::new(r"D:\owned\denied.dat"), &error, false);
        assert!(
            text.contains(&format!("Windows denied access to the {role}"))
                && text.contains(label)
                && text.contains("does not identify a locking process"),
            "Missing qualified Shell access-denial hint: {text}"
        );
    }
}
/// 事前検査で失敗した項目も、開ける実体なら`kind`に実際の種別を返す。
/// 以前は非空フォルダーの`--recursive`なし指定が既定値の"file"のまま報告されていた。
#[test]
fn preflight_failure_reports_the_observed_kind() -> Result<()> {
    let root = fixture("failed-kind")?;
    let _cleanup = Cleanup(root.clone());
    let directory = root.join("nonempty");
    std::fs::create_dir(&directory)?;
    std::fs::write(directory.join("child.txt"), b"x")?;
    // 保護対象の判定で中央metadataの実体を固定するため、事前に作っておく。
    std::fs::create_dir(root.join("metadata"))?;
    let config = Config {
        path: root.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: root.join("metadata").to_string_lossy().into_owned(),
            ..Default::default()
        },
    };
    let result = delete(&config, std::slice::from_ref(&directory), true, false, None)?;
    let item = &result.items[0];
    assert_eq!(item.status, "failed");
    assert_eq!(item.kind, "directory");
    assert!(
        item.error
            .as_deref()
            .is_some_and(|e| e.contains("Nonempty directories require explicit recursive deletion")),
        "{item:?}"
    );
    assert!(directory.join("child.txt").exists());
    Ok(())
}
/// 削除要求の受理後に元名が残っている場合は、到達段階と確認できなかったentryを診断へ含める。
/// POSIX削除の常用で外部handle保持中のdelete-pendingはE2Eから消えたため、この診断の文言とentry名は
/// Coreの単体テストで固定する（名前が無ければ成功する）。
#[test]
fn permanent_absence_check_reports_stage_and_entry_when_name_remains() -> Result<()> {
    let root = fixture("absence-check")?;
    let _cleanup = Cleanup(root.clone());
    let present = root.join("still-present.txt");
    std::fs::write(&present, b"x")?;
    let error = verify_permanent_absence(&present).expect_err("残っている名前は確認失敗になる");
    let text = format!("{error:#}");
    assert!(
        text.contains("Windows accepted a deletion request for the previously fixed object")
            && text.contains("after Prunlet closed its deletion handle")
            && text.contains(&present.display().to_string())
            && text.contains("The source name is still present"),
        "{text}"
    );
    std::fs::remove_file(&present)?;
    verify_permanent_absence(&present)?;
    Ok(())
}
