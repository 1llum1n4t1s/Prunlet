//! Shell起動失敗の検証。

use super::*;

pub(in crate::files::recordless) fn shell_permanent_spawn_fault(
    root: &Path,
    immediate: bool,
) -> Result<Value> {
    use std::{
        io::{Read, Write},
        os::windows::io::AsRawHandle,
        sync::atomic::{AtomicUsize, Ordering},
    };
    let _parents = path::pin_directories(root)?;
    let scope = root.join(format!(
        "shell-permanent-spawn-fault-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir(&scope)?;
    if immediate {
        ImmediateDeleteSetting::capture(&scope).ok_or_else(||anyhow::anyhow!("Explicit immediate-delete setting must already be confirmed on the supplied fixture volume"))?.revalidate(&scope)?;
    }
    let source = scope.join("owned-source");
    let alias = scope.join("external-alias");
    let prefix = b"owned sparse prefix";
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&source)?;
    if !immediate {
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
    if !immediate {
        file.set_len(1u64 << 40)?;
    }
    file.sync_all()?;
    drop(file);
    std::fs::hard_link(&source, &alias)?;
    let ads = PathBuf::from(format!("{}:retained", source.display()));
    let alias_ads = PathBuf::from(format!("{}:retained", alias.display()));
    std::fs::write(&ads, b"owned retained stream")?;
    let original = PinnedFile::open(&source, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
    let before = original.identity()?;
    let acl = security::read_member_security(original.raw())?;
    let streams = native::named_streams(original.raw())?;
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
    assert_eq!(before.links, 2);
    assert_eq!(
        before.size,
        if immediate {
            prefix.len() as u64
        } else {
            1u64 << 40
        }
    );
    assert!(standard.AllocationSize >= 0 && standard.AllocationSize <= 1024 * 1024);
    drop(original);
    let metadata_scope = fixture("shell-permanent-spawn-fault-metadata")?;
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
    let observed = count.clone();
    let selected = source.clone();
    let injected = probe(move |phase, path| {
        let refusal = if immediate {
            Phase::ShellSettingPermanentPermitted
        } else {
            Phase::ShellSizePermanentPermitted
        };
        if path == selected && phase == refusal {
            observed.fetch_add(1, Ordering::SeqCst);
        }
        if phase == Phase::SpawnPermanentWorker {
            bail!("injected permanent worker spawn failure");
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
    assert_eq!(
        count.load(Ordering::SeqCst),
        1,
        "Required actual Shell refusal was not observed"
    );
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].status, "ambiguous");
    let error = result.items[0].error.as_deref().unwrap_or("");
    for expected in [
        "could not be started",
        "not retried",
        "source",
        "Windows Recycle Bin",
        "do not resend",
    ] {
        assert!(
            error.contains(expected),
            "Missing post-Shell failure diagnostic {expected}: {error}"
        );
    }
    for path in [&source, &alias] {
        let fixed = PinnedFile::open(path, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
        assert_eq!(before, fixed.identity()?);
        assert_eq!(acl, security::read_member_security(fixed.raw())?);
        assert_eq!(streams, native::named_streams(fixed.raw())?);
        let mut bytes = vec![0; prefix.len()];
        std::fs::File::open(path)?.read_exact(&mut bytes)?;
        assert_eq!(bytes, prefix);
    }
    assert_eq!(std::fs::read(&ads)?, b"owned retained stream");
    assert_eq!(std::fs::read(&alias_ads)?, b"owned retained stream");
    Ok(
        serde_json::json!({"passed":true,"result":result,"actualWindowsSizeRefusal":!immediate,"actualConfiguredImmediateRefusal":immediate,"shellDispositionCount":1,"permanentWorkerNotStarted":true,"sourceAndExternalAliasPreserved":true,"identityAttributesAclSizeAndStreamsUnchanged":true,"logicalSize":before.size,"allocationSize":standard.AllocationSize,"retainedFixtureRoot":scope,"retainedMetadataRoot":metadata,"resizingOrDeletionResent":false,"productFaultInjection":false}),
    )
}
#[test]
fn native_spawn_failure_keeps_completed_effects_and_unstarted_targets() -> Result<()> {
    // 対象データは開発者固有の固定パスではなく、ゴミ箱が有効なvolumeの一意なfixtureへ作る。
    // TEMPが即時削除設定のvolumeにあるとShellが利用不可を返し、Shell経路の障害注入点
    // （shell-result-verified）へ到達しないため、`PRUNLET_NATIVE_RECYCLE_ROOT`で
    // ゴミ箱が有効なvolumeを指定する。即時削除設定のvolumeでは黙ってskipせず明示的に失敗させる。
    let data = recyclable_fixture("spawn-fault-data")?;
    let _root_cleanup = data.parent().and_then(guard_if_created);
    let _data_cleanup = Cleanup(data.clone());
    let metadata_scope = fixture("spawn-fault-metadata")?;
    let _metadata_cleanup = Cleanup(metadata_scope.clone());
    let metadata = metadata_scope.join("metadata");
    std::fs::create_dir(&metadata)?;
    let config = Config {
        path: metadata_scope.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    for permanent in [false, true] {
        let mut paths = vec![];
        for index in 0..3 {
            let parent = data.join(format!(
                "{}-{index}",
                if permanent { "permanent" } else { "shell" }
            ));
            std::fs::create_dir(&parent)?;
            let target = parent.join(if permanent { "con.txt" } else { "owned.dat" });
            let native_path = PathBuf::from(format!(r"\\?\{}", target.display()));
            std::fs::write(&native_path, b"owned unstarted target must survive")?;
            paths.push(target);
        }
        let unstarted = PinnedFile::open(&paths[1], FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
        let before = unstarted.identity()?;
        let acl = security::read_member_security(unstarted.raw())?;
        drop(unstarted);
        let completed = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let notified = completed.clone();
        let first = paths[0].clone();
        let spawns = AtomicUsize::new(0);
        let finished = if permanent {
            Phase::PermanentRootFinished
        } else {
            Phase::ShellResultVerified
        };
        let spawn_phase = if permanent {
            Phase::SpawnPermanentWorker
        } else {
            Phase::SpawnShellWorker
        };
        let injected = probe(move |phase, path| {
            if path == first && phase == finished {
                *notified.0.lock().unwrap() = true;
                notified.1.notify_all();
            }
            if phase == spawn_phase && spawns.fetch_add(1, Ordering::SeqCst) + 1 == 2 {
                let (done, timed) = completed
                    .1
                    .wait_timeout_while(
                        completed.0.lock().unwrap(),
                        std::time::Duration::from_secs(10),
                        |done| !*done,
                    )
                    .unwrap();
                anyhow::ensure!(
                    !timed.timed_out() && *done,
                    "First actual effect did not precede the injected second-thread failure"
                );
                bail!("injected worker spawn failure");
            }
            Ok(())
        });
        let result = delete_probed(&config, &paths, false, false, &injected)?;
        assert_eq!(result.items.len(), 3);
        assert_eq!(
            result.items[0].status,
            if permanent {
                "permanently_deleted"
            } else {
                "recycled"
            }
        );
        assert_eq!(result.items[1].status, "failed");
        assert_eq!(result.items[2].status, result.items[0].status);
        assert!(
            result.items[1]
                .error
                .as_deref()
                .unwrap_or("")
                .contains("could not be started")
        );
        let retained = PinnedFile::open(&paths[1], FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
        assert_eq!(before, retained.identity()?);
        assert_eq!(acl, security::read_member_security(retained.raw())?);
        assert_eq!(
            std::fs::read(PathBuf::from(format!(r"\\?\{}", paths[1].display())))?,
            b"owned unstarted target must survive"
        );
        assert!(inspect(&paths[0])?.is_none() && inspect(&paths[2])?.is_none());
        for (item, path) in result.items.iter().zip(&paths) {
            assert_eq!(item.path, path.to_string_lossy());
        }
        eprintln!(
            "Native resource-failure proof: permanent={permanent}, first actual effect preceded spawn failure, completed DTOs retained, unstarted object ID/content/ACL/attributes preserved: {result:?}"
        );
    }
    Ok(())
}
