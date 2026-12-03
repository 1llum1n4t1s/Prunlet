//! 並列・競合の検証。

use super::*;

/// 同じhandleを複製し、独立して読めるFileとして返す（テスト専用）。
fn duplicate_file(handle: windows_sys::Win32::Foundation::HANDLE) -> Result<std::fs::File> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::{
        Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle},
        System::Threading::GetCurrentProcess,
    };
    unsafe {
        let current = GetCurrentProcess();
        let mut copy = std::ptr::null_mut();
        if DuplicateHandle(
            current,
            handle,
            current,
            &mut copy,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(std::fs::File::from_raw_handle(copy))
    }
}

pub(super) fn permanent_root_parallel_contract() -> Result<Value> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let scope = fixture("permanent-root-parallel")?;
    let metadata = scope.join("metadata");
    std::fs::create_dir(&metadata)?;
    let config = Config {
        path: scope.join("config.json"),
        data: crate::config::ConfigData {
            backup_directory: metadata.to_string_lossy().into(),
            ..Default::default()
        },
    };
    let mut paths = vec![];
    for index in 0..8 {
        let parent = scope.join(format!("root-{index}"));
        std::fs::create_dir(&parent)?;
        let target = parent.join("con.txt");
        let bytes = b"owned independent reserved leaf";
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(PathBuf::from(format!("\\\\?\\{}", target.display())))?;
        std::io::Write::write_all(&mut file, bytes)?;
        paths.push(target);
    }
    let active = Arc::new(AtomicUsize::new(0));
    let maximum = Arc::new(AtomicUsize::new(0));
    let arrivals = Arc::new((Mutex::new(0usize), std::sync::Condvar::new()));
    let a = active.clone();
    let m = maximum.clone();
    let injected = probe(move |phase, _| {
        if phase == Phase::PermanentRootStart {
            let current = a.fetch_add(1, Ordering::SeqCst) + 1;
            m.fetch_max(current, Ordering::SeqCst);
            if current > 4 {
                bail!("Permanent root worker limit exceeded");
            }
            let mut count = arrivals.0.lock().unwrap();
            *count += 1;
            arrivals.1.notify_all();
            let threshold = if *count <= 4 { 4 } else { 8 };
            let (count, timed) = arrivals
                .1
                .wait_timeout_while(count, std::time::Duration::from_secs(10), |count| {
                    *count < threshold
                })
                .unwrap();
            if timed.timed_out() && *count < threshold {
                bail!("Four permanent roots did not reach independent workers concurrently");
            }
        } else if phase == Phase::PermanentRootFinished {
            a.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    });
    let result = delete_probed(&config, &paths, false, false, &injected)?;
    assert!(
        result
            .items
            .iter()
            .all(|item| item.status == "permanently_deleted"),
        "{result:?}"
    );
    assert_eq!(maximum.load(Ordering::SeqCst), 4);
    assert_eq!(active.load(Ordering::SeqCst), 0);
    for (item, path) in result.items.iter().zip(&paths) {
        assert_eq!(item.path, path.to_string_lossy());
    }
    Ok(
        serde_json::json!({"independentRoots":8,"maximumConcurrentPermanentWorkers":4,"allPermanentlyDeleted":true,"resultInputOrder":true,"retainedFixtureRoot":scope}),
    )
}
pub(in crate::files::recordless) fn oversize_root_race_contract(
    mode: &str,
    root: &Path,
) -> Result<Value> {
    use std::{
        io::Write,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };
    if !["replace", "lock"].contains(&mode) {
        bail!("Unknown oversized root race");
    }
    let data = root.join(format!("oversize-{mode}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&data)?;
    let source = data.join("owned-sparse");
    let moved = data.join("original-moved");
    let mut sparse = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .access_mode(windows_sys::Win32::Foundation::GENERIC_READ | GENERIC_WRITE | READ_CONTROL)
        .open(&source)?;
    let mut returned = 0;
    if unsafe {
        windows_sys::Win32::System::IO::DeviceIoControl(
            sparse.as_raw_handle(),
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
    let prefix = b"owned sparse prefix";
    sparse.write_all(prefix)?;
    sparse.set_len(1u64 << 40)?;
    sparse.sync_all()?;
    let before = native::identity(sparse.as_raw_handle())?;
    let security_bytes = security::read_member_security(sparse.as_raw_handle())?;
    let mut standard: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
    if unsafe {
        GetFileInformationByHandleEx(
            sparse.as_raw_handle(),
            FileStandardInfo,
            (&mut standard as *mut FILE_STANDARD_INFO).cast(),
            std::mem::size_of::<FILE_STANDARD_INFO>() as u32,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    if before.size != (1u64 << 40)
        || standard.AllocationSize < 0
        || standard.AllocationSize > 1024 * 1024
    {
        bail!("Owned sparse logical/allocation proof failed");
    }
    drop(sparse);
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
    let checkpoints = Arc::new(AtomicUsize::new(0));
    let observed = checkpoints.clone();
    let holder = Arc::new(Mutex::new(None));
    let held = holder.clone();
    let selected = source.clone();
    let destination = moved.clone();
    let replace = mode == "replace";
    let injected = probe(move |phase, path| {
        if phase == Phase::ShellSizePermanentPermitted && path == selected {
            if observed.fetch_add(1, Ordering::SeqCst) != 0 {
                bail!("Size-only race checkpoint was repeated");
            }
            if replace {
                std::fs::rename(&selected, &destination)?;
                std::fs::write(&selected, b"replacement must survive")?;
            } else {
                *held.lock().unwrap() = Some(
                    std::fs::OpenOptions::new()
                        .read(true)
                        .share_mode(FILE_SHARE_READ)
                        .open(&selected)?,
                );
            }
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
    holder.lock().unwrap().take();
    assert_eq!(
        checkpoints.load(Ordering::SeqCst),
        1,
        "Actual Windows size-only refusal was not reached"
    );
    assert_eq!(result.items[0].status, "ambiguous");
    let error = result.items[0].error.as_deref().unwrap_or("");
    assert!(
        error.contains("permanently")
            && (error.contains("not retried") || error.contains("do not resend")),
        "Missing partial/no-retry diagnostic: {error}"
    );
    let original = if replace { &moved } else { &source };
    let actual = PinnedFile::open(original, FILE_READ_ATTRIBUTES | READ_CONTROL, 7)?;
    assert!(before.same_object(&actual.identity()?));
    assert_eq!(before.attributes, actual.identity()?.attributes);
    assert_eq!(
        security_bytes,
        security::read_member_security(actual.raw())?
    );
    drop(actual);
    if replace {
        assert_eq!(std::fs::read(&source)?, b"replacement must survive");
    } else {
        assert!(!moved.exists());
    }
    let cleanup = shrink_owned_sparse(original, &before, &security_bytes, prefix)?;
    Ok(
        serde_json::json!({"passed":true,"mode":mode,"result":result,"checkpointCount":1,"actualWindowsSizeRefusal":true,"logicalSizeBefore":before.size,"allocationSizeBefore":standard.AllocationSize,"originalAndReplacementPreserved":true,"boundedOwnedSparseCleanup":cleanup,"retainedFixtureRoot":data,"metadataRoot":metadata,"productFaultInjection":false}),
    )
}
pub(super) fn shrink_owned_sparse(
    path: &Path,
    expected: &FileIdentity,
    security_bytes: &[u8],
    prefix: &[u8],
) -> Result<Value> {
    use std::io::{Read, Seek, SeekFrom};
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Range {
        offset: i64,
        length: i64,
    }
    let _parents = path::pin_directories(
        path.parent()
            .ok_or_else(|| anyhow::anyhow!("Missing sparse fixture parent"))?,
    )?;
    let fixed = PinnedFile::open(
        path,
        GENERIC_WRITE
            | windows_sys::Win32::Foundation::GENERIC_READ
            | FILE_READ_ATTRIBUTES
            | READ_CONTROL,
        1,
    )?;
    let original = fixed.identity()?;
    if !expected.same_object(&original)
        || original.attributes != expected.attributes
        || original.size != expected.size
        || original.links != 1
        || original.is_reparse()
        || security::read_member_security(fixed.raw())? != security_bytes
        || !native::named_streams(fixed.raw())?.is_empty()
    {
        bail!("Sparse fixture state changed; retained without resizing");
    }
    let query = Range {
        offset: 0,
        length: original.size.try_into()?,
    };
    let mut ranges = vec![Range::default(); 4096];
    let mut returned = 0;
    if unsafe {
        windows_sys::Win32::System::IO::DeviceIoControl(
            fixed.raw(),
            0x940CF,
            (&query as *const Range).cast(),
            16,
            ranges.as_mut_ptr().cast(),
            (ranges.len() * 16) as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    if returned as usize > ranges.len() * 16 || returned % 16 != 0 {
        bail!("Invalid sparse allocation range buffer; retained");
    }
    ranges.truncate(returned as usize / 16);
    let mut allocated = 0u64;
    let mut prior_end = 0u64;
    let mut prefix_seen = vec![false; prefix.len()];
    let mut file = duplicate_file(fixed.raw())?;
    for range in &ranges {
        if range.offset < 0 || range.length <= 0 {
            bail!("Invalid sparse allocated range; retained");
        }
        let start = range.offset as u64;
        let length = range.length as u64;
        let end = start
            .checked_add(length)
            .ok_or_else(|| anyhow::anyhow!("Sparse range overflow"))?;
        allocated = allocated
            .checked_add(length)
            .ok_or_else(|| anyhow::anyhow!("Sparse allocation overflow"))?;
        if start < prior_end || end > original.size || allocated > 1024 * 1024 {
            bail!("Sparse allocation exceeded its owned bounded proof; retained");
        }
        prior_end = end;
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = vec![0; length as usize];
        file.read_exact(&mut bytes)?;
        for (index, byte) in bytes.iter().enumerate() {
            let position = start + index as u64;
            let expected_byte = if position < (prefix.len() as u64) {
                prefix_seen[position as usize] = true;
                prefix[position as usize]
            } else {
                0
            };
            if *byte != expected_byte {
                bail!(
                    "Sparse allocated content changed at byte {position}; retained without resizing"
                );
            }
        }
    }
    if prefix_seen.iter().any(|seen| !*seen) {
        bail!("Sparse prefix was not fully covered by allocation proof; retained");
    }
    fixed.require_unchanged()?;
    if security::read_member_security(fixed.raw())? != security_bytes
        || !native::named_streams(fixed.raw())?.is_empty()
    {
        bail!("Sparse metadata changed after proof; retained");
    }
    file.set_len(prefix.len() as u64)?;
    file.sync_all()?;
    let final_identity = fixed.identity()?;
    if !expected.same_object(&final_identity)
        || final_identity.attributes != expected.attributes
        || security::read_member_security(fixed.raw())? != security_bytes
    {
        bail!("Sparse fixture finalization did not preserve native identity/attributes/security");
    }
    Ok(
        serde_json::json!({"path":path,"resizedOwnedFixture":true,"logicalSize":final_identity.size,"verifiedAllocatedBytes":allocated,"verifiedAllocatedRanges":ranges.len(),"securityUnchanged":true}),
    )
}
