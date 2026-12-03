//! ゴミ箱移動直前の置換の検証。

use super::*;

/// ネイティブRecycle検証の根。`PRUNLET_NATIVE_RECYCLE_ROOT`があればそれを使い、
/// 未指定ならTEMP配下（外部検証パスのみ許可）に一意のfixtureを作る。
/// 開発者固有の固定パスへは依存しない。どのvolumeで検証するかは指定したパス（TEMP）のvolumeで決まる。
pub(super) fn native_recycle_root(label: &str) -> Result<PathBuf> {
    match std::env::var_os("PRUNLET_NATIVE_RECYCLE_ROOT") {
        Some(root) => Ok(PathBuf::from(root)),
        None => fixture(label),
    }
}
/// `native_recycle_root`が自前で作った根（外部指定でないもの）だけを消すガードを返す。
pub(super) fn guard_if_created(root: &Path) -> Option<Cleanup> {
    std::env::var_os("PRUNLET_NATIVE_RECYCLE_ROOT")
        .is_none()
        .then(|| Cleanup(root.to_owned()))
}
/// ゴミ箱が有効なvolume上の一意なfixtureを作る。`native_recycle_root`の根は再実行で衝突しないよう
/// 一意のサブディレクトリを切り、volumeが即時削除設定なら明示的に失敗させる（検証側の不整合を隠さない）。
pub(super) fn recyclable_fixture(label: &str) -> Result<PathBuf> {
    let root = native_recycle_root(label)?;
    // 検証の失敗で返すときは、自前で作った根を残さない。成功時は呼び出し側が片付ける。
    let failure_cleanup = guard_if_created(&root);
    std::fs::create_dir_all(&root)?;
    let _parents = path::pin_directories(&root)?;
    let data = root.join(format!("{label}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&data)?;
    eprintln!(
        "Retained native fixture for Prunlet cleanup: {}",
        data.display()
    );
    if ImmediateDeleteSetting::capture(&data).is_some() {
        bail!(
            "This test requires a recyclable fixture volume: set PRUNLET_NATIVE_RECYCLE_ROOT to a directory on a volume whose Recycle Bin is enabled (TEMP is on an immediate-delete volume): {}",
            data.display()
        );
    }
    std::mem::forget(failure_cleanup);
    Ok(data)
}
pub(in crate::files::recordless) fn before_recycle_contract(
    mode: &str,
    root: &Path,
) -> Result<Value> {
    use std::{
        io::{Read, Write},
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        sync::atomic::{AtomicUsize, Ordering},
    };
    if !["replace", "alias", "attributes", "large"].contains(&mode) {
        bail!("Unknown before-recycle mode");
    }
    let _parents = path::pin_directories(root)?;
    let data = root.join(format!("before-recycle-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&data)?;
    eprintln!("Retained before-recycle fixture: {}", data.display());
    let source = data.join("source.txt");
    let moved = data.join("original-moved.txt");
    let alias = data.join("original-alias.txt");
    let replacement_alias = data.join("replacement-alias.txt");
    let prefix = b"owned before-recycle original";
    let large = mode == "large";
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .access_mode(windows_sys::Win32::Foundation::GENERIC_READ | GENERIC_WRITE | READ_CONTROL)
        .open(&source)?;
    if large {
        let mut returned = 0;
        if unsafe {
            windows_sys::Win32::System::IO::DeviceIoControl(
                file.as_raw_handle(),
                0x900C4,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    file.write_all(prefix)?;
    if large {
        file.set_len(1u64 << 40)?;
    }
    file.sync_all()?;
    drop(file);
    if !large {
        std::fs::write(format!("{}:race", source.display()), b"owned original ADS")?;
        std::fs::hard_link(&source, &alias)?;
    }
    let original = PinnedFile::open(&source, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
    let before = original.identity()?;
    let original_id = native::legacy_identity(original.raw())?;
    let security_bytes = security::read_member_security(original.raw())?;
    let original_streams = native::named_streams(original.raw())?;
    let mut standard: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
    if unsafe {
        GetFileInformationByHandleEx(
            original.raw(),
            FileStandardInfo,
            (&mut standard as *mut FILE_STANDARD_INFO).cast(),
            std::mem::size_of::<FILE_STANDARD_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    if large
        && (before.size != 1u64 << 40
            || standard.AllocationSize < 0
            || standard.AllocationSize > 1024 * 1024)
    {
        bail!("Sparse original logical/allocation proof failed");
    }
    if ImmediateDeleteSetting::capture(&source).is_some() {
        bail!("Before-recycle probe requires a recyclable fixture volume");
    }
    let metadata_scope = fixture("before-recycle-metadata")?;
    let metadata = metadata_scope.join("metadata");
    std::fs::create_dir(&metadata)?;
    let config = Config {
        path: metadata_scope.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    let count = Arc::new(AtomicUsize::new(0));
    let observed = Arc::new(Mutex::new(serde_json::json!({})));
    let checkpoint_count = count.clone();
    let evidence = observed.clone();
    let selected = source.clone();
    let parked = moved.clone();
    let replacement_anchor = replacement_alias.clone();
    let selected_mode = mode.to_owned();
    let injected = probe(move |phase, path| {
        if phase == Phase::BeforeShell && path == selected {
            if checkpoint_count.fetch_add(1, Ordering::SeqCst) != 0 {
                bail!("Before-recycle checkpoint repeated");
            }
            std::fs::rename(&selected, &parked)?;
            if selected_mode == "alias" {
                std::fs::write(&replacement_anchor, b"owned before-recycle replacement")?;
                std::fs::hard_link(&replacement_anchor, &selected)?;
            } else {
                std::fs::write(&selected, b"owned before-recycle replacement")?;
            }
            std::fs::write(
                format!("{}:race", selected.display()),
                b"owned replacement ADS",
            )?;
            if selected_mode == "attributes" {
                let wide = native::win32_path(&selected)?;
                if unsafe {
                    SetFileAttributesW(
                        wide.as_ptr(),
                        FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_ARCHIVE,
                    )
                } == 0
                {
                    return Err(std::io::Error::last_os_error().into());
                }
            }
            let replacement = PinnedFile::open(&selected, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
            let identity = replacement.identity()?;
            *evidence.lock().unwrap() = serde_json::json!({"replacementId":native::legacy_identity(replacement.raw())?,"replacementAttributes":identity.attributes,"replacementLinks":identity.links,"replacementSecurityHex":hex::encode(security::read_member_security(replacement.raw())?)});
        }
        if phase == Phase::ShellSizePermanentPermitted && path == selected {
            evidence.lock().unwrap()["actualWindowsSizeRefusal"] = serde_json::json!(true);
        }
        if phase == Phase::ShellResultObserved {
            // 他の並列テストのShell結果には介入せず、この置換IDの証拠だけを収集する。
            let Ok(fixed) = PinnedFile::open(path, FILE_READ_ATTRIBUTES | READ_CONTROL, 7) else {
                return Ok(());
            };
            let Ok(actual_id) = native::legacy_identity(fixed.raw()) else {
                return Ok(());
            };
            let mut proof = evidence.lock().unwrap();
            if proof["replacementId"] != actual_id {
                return Ok(());
            }
            proof["destination"] = serde_json::json!(path);
            proof["destinationId"] = serde_json::json!(actual_id);
            proof["destinationAttributes"] = serde_json::json!(fixed.identity()?.attributes);
            proof["destinationSecurityHex"] =
                serde_json::json!(hex::encode(security::read_member_security(fixed.raw())?));
        }
        Ok(())
    });
    let result = delete_probed(
        &config,
        std::slice::from_ref(&source),
        false,
        false,
        &injected,
    )?;
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(result.items[0].status, "ambiguous");
    let warning = result.items[0].error.as_deref().unwrap_or("");
    assert!(warning.contains("The operation was not retried"));
    assert!(warning.contains("Inspect source and Windows Recycle Bin before further action"));
    let mut proof = observed.lock().unwrap().clone();
    assert!(proof["replacementId"].is_string());
    assert_ne!(proof["replacementId"], original_id);
    if large {
        assert_eq!(proof["actualWindowsSizeRefusal"], serde_json::json!(true));
        assert!(
            proof.get("destination").is_none(),
            "Large replacement must remain at the original source name"
        );
        assert!(source.exists());
    }
    let retained = PinnedFile::open(&moved, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
    let after = retained.identity()?;
    assert!(before.same_object(&after));
    assert_eq!(before.attributes, after.attributes);
    assert_eq!(before.size, after.size);
    assert_eq!(before.links, after.links);
    assert_eq!(original_streams, native::named_streams(retained.raw())?);
    assert_eq!(
        security_bytes,
        security::read_member_security(retained.raw())?
    );
    drop(retained);
    let mut bytes = vec![0; prefix.len()];
    std::fs::File::open(&moved)?.read_exact(&mut bytes)?;
    assert_eq!(bytes, prefix);
    if !large {
        assert_eq!(
            std::fs::read(format!("{}:race", moved.display()))?,
            b"owned original ADS"
        );
        assert_eq!(std::fs::read(&alias)?, prefix);
        assert!(
            before.same_object(&PinnedFile::open(&alias, FILE_READ_ATTRIBUTES, 7)?.identity()?)
        );
    }
    let replacement_location = if let Some(destination) = proof["destination"].as_str() {
        assert!(!source.exists());
        assert_eq!(proof["destinationId"], proof["replacementId"]);
        assert_eq!(
            proof["destinationAttributes"],
            proof["replacementAttributes"]
        );
        PathBuf::from(destination)
    } else {
        source.clone()
    };
    let fixed = PinnedFile::open(
        &replacement_location,
        FILE_READ_ATTRIBUTES | READ_CONTROL,
        7,
    )?;
    assert_eq!(
        native::legacy_identity(fixed.raw())?,
        proof["replacementId"]
    );
    if large {
        assert_eq!(replacement_location, source);
        proof["retainedAtSource"] = serde_json::json!(true);
        proof["sourcePath"] = serde_json::json!(source);
    }
    assert_eq!(
        serde_json::json!(fixed.identity()?.attributes),
        proof["replacementAttributes"]
    );
    assert_eq!(
        serde_json::json!(fixed.identity()?.links),
        proof["replacementLinks"]
    );
    // Binへの移動時にWindowsが継承ACLを変えるため、移動後のsecurityを再照合する。
    let expected_security = if proof["destination"].is_string() {
        &proof["destinationSecurityHex"]
    } else {
        &proof["replacementSecurityHex"]
    };
    assert_eq!(
        hex::encode(security::read_member_security(fixed.raw())?),
        *expected_security
    );
    assert_eq!(
        std::fs::read(&replacement_location)?,
        b"owned before-recycle replacement"
    );
    assert_eq!(native::named_streams(fixed.raw())?.len(), 1);
    assert_eq!(
        std::fs::read(format!("{}:race", replacement_location.display()))?,
        b"owned replacement ADS"
    );
    if mode == "alias" {
        assert_eq!(
            std::fs::read(&replacement_alias)?,
            b"owned before-recycle replacement"
        );
    }
    drop(fixed);
    drop(original);
    let cleanup = if large {
        shrink_owned_sparse(&moved, &before, &security_bytes, prefix)?
    } else {
        serde_json::Value::Null
    };
    Ok(
        serde_json::json!({"passed":true,"mode":mode,"checkpointCount":1,"result":result,"originalId":original_id,"originalPath":moved,"originalAlias":if large {None}else{Some(alias)},"originalPreserved":true,"replacementPreserved":true,"replacement":proof,"largeSparse":large,"logicalSizeBefore":before.size,"allocationSizeBefore":standard.AllocationSize,"boundedOwnedSparseCleanup":cleanup,"retainedFixtureRoot":data,"metadataRoot":metadata,"productFaultInjection":false,"scope":"candidate-source cfg(test) Core and actual Windows Shell; fixtures and Bin items retained without deletion retry"}),
    )
}
#[test]
fn native_before_recycle_replacement_retains_both_identities() -> Result<()> {
    let root = native_recycle_root("native-before-recycle")?;
    let _root_cleanup = guard_if_created(&root);
    for mode in ["replace", "alias", "attributes", "large"] {
        let result = before_recycle_contract(mode, &root)?;
        // 契約関数が報告用に残したfixtureのうち、このテストが作ったものを消す。
        let _data_cleanup = result["retainedFixtureRoot"]
            .as_str()
            .map(|p| Cleanup(PathBuf::from(p)));
        let _metadata_cleanup = result["metadataRoot"]
            .as_str()
            .and_then(|p| Path::new(p).parent())
            .map(|p| Cleanup(p.to_owned()));
        eprintln!("Retained before-recycle proof: {result}");
    }
    Ok(())
}
