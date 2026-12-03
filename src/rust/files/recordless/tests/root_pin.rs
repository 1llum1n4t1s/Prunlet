//! rootの固定の検証入口。

use super::*;

// 外部fixtureの実体を通常preflightに渡し、製品と同じDELETE handleを観測する。
pub(in crate::files::recordless) fn root_pin_contract(kind: &str, fixture: &Path) -> Result<Value> {
    use windows_sys::Win32::Foundation::HANDLE;
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryObject(
            handle: HANDLE,
            class: u32,
            info: *mut std::ffi::c_void,
            length: u32,
            returned: *mut u32,
        ) -> i32;
    }
    anyhow::ensure!(
        matches!(
            kind,
            "file" | "directory" | "child" | "read-denied-delete-allowed"
        ),
        "Unknown root pin fixture"
    );
    let base = if kind == "child" {
        fixture.join("parent")
    } else {
        fixture.to_owned()
    };
    let source = base.join("source");
    let moved = base.join("moved");
    anyhow::ensure!(!moved.exists(), "Fixture destination must be absent");
    let config = Config {
        path: fixture.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: fixture.join("metadata").to_string_lossy().into_owned(),
            ..Default::default()
        },
    };
    let prepared = prepare(&config, &source, true)?.context("Missing fixed fixture")?;
    anyhow::ensure!(
        prepared.identity.is_directory() == (kind == "directory")
            && !prepared.identity.is_reparse(),
        "Fixture type differs"
    );
    let original_id = native::legacy_identity(
        prepared
            .original
            .as_ref()
            .context("Missing original pin")?
            .raw(),
    )?;
    let fixed = prepared.root.as_ref().context("Missing delete pin")?;
    let mut object = [0u8; 56];
    let mut returned = 0u32;
    let status = unsafe {
        NtQueryObject(
            fixed.raw(),
            0,
            object.as_mut_ptr().cast(),
            object.len() as u32,
            &mut returned,
        )
    };
    anyhow::ensure!(
        status >= 0 && returned == 56,
        "NtQueryObject failed: status={status}, length={returned}"
    );
    let granted = u32::from_ne_bytes(object[4..8].try_into()?);
    anyhow::ensure!(
        granted & (DELETE | FILE_READ_ATTRIBUTES) == DELETE | FILE_READ_ATTRIBUTES
            && granted & (READ_CONTROL | FILE_READ_DATA) == 0,
        "Delete pin has unexpected access: {granted:08X}"
    );
    let rename = std::fs::rename(&source, &moved).expect_err("Pinned source was renamed");
    anyhow::ensure!(
        rename.raw_os_error() == Some(32),
        "Pinned rename failed for unexpected reason: {rename}"
    );
    fixed.verify_named()?;
    drop(prepared);
    std::fs::rename(&source, &moved).context("Rename after pin release failed")?;
    let after = PinnedFile::open(&moved, FILE_READ_ATTRIBUTES, 7)?;
    anyhow::ensure!(
        native::legacy_identity(after.raw())? == original_id,
        "Fixture identity changed after rename"
    );
    Ok(
        serde_json::json!({"passed":true,"kind":kind,"source":source,"moved":moved,"originalId":original_id,"grantedAccess":granted,"renameWhileHeldError":32,"renameAfterReleaseSucceeded":true,"scope":"same-source cfg(test) actual preflight, not shipping CLI/MCP"}),
    )
}
