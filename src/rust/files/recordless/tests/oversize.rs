//! ゴミ箱に大きすぎる対象の検証。

use super::*;

pub(in crate::files::recordless) fn oversize_native_contract(
    mode: &str,
    bin_root: &Path,
) -> Result<Value> {
    use std::{
        io::Write,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
    };
    if !["rendezvous", "locked-child"].contains(&mode) {
        bail!("Unknown oversize native boundary mode");
    }
    let _bin_pin = path::pin_directories(bin_root)?;
    let root_parallel_proof = if mode == "rendezvous" {
        Some(permanent_root_parallel_contract()?)
    } else {
        None
    };
    let data = bin_root.join(format!("oversize-{mode}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&data)?;
    let metadata_scope = fixture(&format!("oversize-{mode}-metadata"))?;
    let metadata = metadata_scope.join("metadata");
    std::fs::create_dir(&metadata)?;
    let config = Config {
        path: metadata_scope.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    let survivor = data.join("surviving-alias");
    let original_bytes = b"owned native shared hardlink content";
    std::fs::write(&survivor, original_bytes)?;
    let ads = PathBuf::from(format!("{}:retained", survivor.display()));
    std::fs::write(&ads, b"owned native alternate stream")?;
    let roots = [data.join("first-root"), data.join("second-root")];
    let mut sparse = Vec::new();
    let mut sparse_proofs = Vec::new();
    for root in &roots {
        std::fs::create_dir(root)?;
        let path = root.join("z-oversized-sparse");
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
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
        file.write_all(b"owned sparse prefix")?;
        file.set_len(1u64 << 40)?;
        file.sync_all()?;
        let identity = native::identity(file.as_raw_handle())?;
        let mut info: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
        if unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileStandardInfo,
                (&mut info as *mut FILE_STANDARD_INFO).cast(),
                std::mem::size_of::<FILE_STANDARD_INFO>() as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        if identity.size != (1u64 << 40)
            || info.AllocationSize < 0
            || info.AllocationSize > 1024 * 1024
        {
            bail!("Native sparse fixture did not prove logical size and bounded allocation");
        }
        sparse_proofs.push(serde_json::json!({"path":path,"logicalSize":identity.size,"allocationSize":info.AllocationSize,"fileId":hex::encode_upper(identity.id)}));
        sparse.push((
            path,
            identity,
            security::read_member_security(file.as_raw_handle())?,
        ));
        drop(file);
        std::fs::hard_link(&survivor, root.join("alias-0"))?;
        std::fs::hard_link(&survivor, root.join("alias-1"))?;
    }
    let held = PinnedFile::open(&survivor, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
    let before = held.identity()?;
    let security_before = security::read_member_security(held.raw())?;
    let streams_before = native::named_streams(held.raw())?;
    let dry = delete(&config, &roots, true, true, None)?;
    assert!(dry.items.iter().all(|item| item.status == "would_recycle"));
    assert_eq!(std::fs::read_dir(&metadata)?.count(), 0);
    let shell_count = Arc::new(AtomicUsize::new(0));
    let root_count = Arc::new(AtomicUsize::new(0));
    let mutation_reached = Arc::new(AtomicBool::new(false));
    let concurrent_shell = Arc::new(AtomicBool::new(false));
    let shell_barrier = Arc::new((Mutex::new(0usize), std::sync::Condvar::new()));
    let holder = Arc::new(Mutex::new(None::<std::fs::File>));
    let shell_seen = shell_count.clone();
    let roots_seen = root_count.clone();
    let mutation = mutation_reached.clone();
    let child = roots[1].join("alias-0");
    let mode_owned = mode.to_owned();
    let held_file = holder.clone();
    let concurrent = concurrent_shell.clone();
    let first_root = roots[0].clone();
    let second_root = roots[1].clone();
    let root_completion = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let permanent_barrier = Arc::new((Mutex::new(0usize), std::sync::Condvar::new()));
    let injected = probe(move |phase, path| {
        if phase == Phase::PermanentRootFinished && path == first_root {
            *root_completion.0.lock().unwrap() = true;
            root_completion.1.notify_all();
        }
        if phase == Phase::PermanentRootStart {
            if mode_owned == "rendezvous" {
                let mut arrivals = permanent_barrier.0.lock().unwrap();
                *arrivals += 1;
                permanent_barrier.1.notify_all();
                let (arrivals, timed) = permanent_barrier
                    .1
                    .wait_timeout_while(arrivals, std::time::Duration::from_secs(10), |count| {
                        *count < 2
                    })
                    .unwrap();
                if timed.timed_out() && *arrivals < 2 {
                    bail!("Two actual permanent roots did not reach their worker concurrently");
                }
            } else if path == second_root {
                let (done, timed) = root_completion
                    .1
                    .wait_timeout_while(
                        root_completion.0.lock().unwrap(),
                        std::time::Duration::from_secs(10),
                        |done| !*done,
                    )
                    .unwrap();
                if timed.timed_out() && !*done {
                    bail!("First root failed before the second-root fault boundary");
                }
            }
        }
        if phase == Phase::BeforeShell && mode_owned == "rendezvous" {
            let (mut arrivals, notify) = (shell_barrier.0.lock().unwrap(), &shell_barrier.1);
            *arrivals += 1;
            notify.notify_all();
            let (arrivals, timed) = notify
                .wait_timeout_while(arrivals, std::time::Duration::from_secs(10), |count| {
                    *count < 2
                })
                .unwrap();
            if timed.timed_out() && *arrivals < 2 {
                bail!("Two actual native Shell workers did not rendezvous before deletion");
            }
            concurrent.store(true, Ordering::SeqCst);
        }
        if phase == Phase::ShellPermanentPermitted {
            shell_seen.fetch_add(1, Ordering::SeqCst);
        }
        if phase != Phase::PermanentRootStart {
            return Ok(());
        }
        if shell_seen.load(Ordering::SeqCst) != 2 {
            bail!("Permanent deletion started before all Shell dispositions completed");
        }
        let index = roots_seen.fetch_add(1, Ordering::SeqCst);
        if index == 1 && mode_owned == "locked-child" {
            *held_file.lock().unwrap() = Some(
                std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(FILE_SHARE_READ)
                    .open(&child)?,
            );
            mutation.store(true, Ordering::SeqCst);
        }
        Ok(())
    });
    let result = delete_probed(&config, &roots, false, true, &injected)?;
    holder.lock().unwrap().take();
    eprintln!("Native oversized root outcomes: {result:?}");
    assert_eq!(shell_count.load(Ordering::SeqCst), 2);
    assert_eq!(root_count.load(Ordering::SeqCst), 2);
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].status, "permanently_deleted");
    if mode == "locked-child" {
        // 開いたままの子は削除できず、その根だけが失敗し、残りの根は完了する。
        assert!(mutation_reached.load(Ordering::SeqCst));
        assert!(matches!(
            result.items[1].status.as_str(),
            "failed" | "ambiguous"
        ));
        assert!(roots[1].join("alias-0").exists());
        assert!(!roots[0].exists());
    } else {
        assert!(
            result
                .items
                .iter()
                .all(|item| item.status == "permanently_deleted")
        );
        assert!(!roots[0].exists() && !roots[1].exists());
        assert!(concurrent_shell.load(Ordering::SeqCst));
    }
    let after = held.identity()?;
    assert!(before.same_object(&after));
    assert_eq!(security::read_member_security(held.raw())?, security_before);
    assert_eq!(native::named_streams(held.raw())?, streams_before);
    assert_eq!(std::fs::read(&survivor)?, original_bytes);
    assert_eq!(std::fs::read(&ads)?, b"owned native alternate stream");
    let mut cleanup = Vec::new();
    for (path, identity, security_bytes) in sparse {
        if let Some(current) = inspect(&path)? {
            if !identity.same_object(&current.identity()?) || current.identity()?.links != 1 {
                bail!("Sparse fixture identity changed; retained without resizing");
            }
            drop(current);
            cleanup.push(shrink_owned_sparse(
                &path,
                &identity,
                &security_bytes,
                b"owned sparse prefix",
            )?);
        }
    }
    let metadata_members: Vec<_> = std::fs::read_dir(&metadata)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<std::result::Result<_, _>>()?;
    assert_eq!(
        metadata_members,
        [std::ffi::OsString::from("maintenance.lock")]
    );
    Ok(
        serde_json::json!({"passed":true,"mode":mode,"result":result,"shellDispositions":2,"allShellBeforePermanent":true,"concurrentShellRendezvous":concurrent_shell.load(Ordering::SeqCst),"permanentRootStarts":2,"rootParallelProof":root_parallel_proof,"mutationReached":mutation_reached.load(Ordering::SeqCst),"sparseProofs":sparse_proofs,"boundedOwnedSparseCleanup":cleanup,"retainedFixtureRoot":data,"metadataRoot":metadata,"productFaultInjection":false}),
    )
}
