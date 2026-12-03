use crate::{
    config::Config,
    platform::windows::{
        self as native, OwnedHandle,
        path::{self, DirectoryLease},
    },
    service::Progress,
};
use anyhow::{Result, bail};
use std::{
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, Security::SECURITY_ATTRIBUTES, Storage::FileSystem::*, System::IO::OVERLAPPED,
};
pub struct Coordination {
    _parents: DirectoryLease,
    _handle: Option<OwnedHandle>,
}
pub fn acquire(
    config: &Config,
    targets: Option<&[PathBuf]>,
    progress: Option<&Progress>,
) -> Result<Coordination> {
    acquire_core(config, targets, progress, true)
}
pub fn acquire_readonly(config: &Config, progress: Option<&Progress>) -> Result<Coordination> {
    acquire_core(config, None, progress, false)
}
fn acquire_core(
    config: &Config,
    targets: Option<&[PathBuf]>,
    progress: Option<&Progress>,
    create: bool,
) -> Result<Coordination> {
    let root = path::absolute(Path::new(&config.data.backup_directory))?;
    let parents = path::pin_directories(&root)?;
    for fixed in &parents.handles {
        fixed.reject_case_sensitive()?;
    }
    let lock = root.join("maintenance.lock");
    let name = native::win32_path(&lock)?;
    // 作成する場合（OPEN_ALWAYS）だけ、所有者を実効ユーザーに明示する。管理者トークンでは既定の所有者が
    // Administratorsになり、他の私的metadataと食い違うため。DACLは親から継承させる。既存のロックを開く場合
    // （OPEN_EXISTING）は記述子を渡さず、所有者も検査しない（既存のAdministrators所有のロックを拒否しない）。
    let owner = if create {
        Some(native::security::owner_only_descriptor()?)
    } else {
        None
    };
    let attributes = owner.as_ref().map(|descriptor| SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.as_ptr(),
        bInheritHandle: 0,
    });
    let started = Instant::now();
    let mut next_report = Duration::from_secs(1);
    let mut reported = false;
    let mut report = |done: bool| {
        if done && reported || (!done && started.elapsed() >= next_report) {
            if let Some(progress) = progress {
                let elapsed = started.elapsed().as_secs_f64();
                let message = if done {
                    format!("[prunlet] Recovery lock acquired after {elapsed:.1}s.")
                } else {
                    format!("[prunlet] Waiting for recovery lock ({elapsed:.1}s elapsed).")
                };
                progress(
                    serde_json::json!({"kind":"recoveryLock","elapsedSeconds":elapsed,"completed":done,"acquired":done,"message":message}),
                );
            }
            reported = true;
            next_report = started.elapsed() + Duration::from_secs(5);
        }
    };
    let handle = loop {
        let raw = unsafe {
            CreateFileW(
                name.as_ptr(),
                if targets.is_some() {
                    GENERIC_READ
                } else {
                    GENERIC_READ | GENERIC_WRITE
                },
                if targets.is_some() {
                    FILE_SHARE_READ
                } else {
                    0
                },
                attributes.as_ref().map_or(null(), |a| a as *const _),
                if create { OPEN_ALWAYS } else { OPEN_EXISTING },
                FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        if raw != INVALID_HANDLE_VALUE {
            break unsafe { OwnedHandle::from_raw(raw)? };
        }
        let error = std::io::Error::last_os_error();
        if !create && matches!(error.raw_os_error(), Some(2 | 3)) {
            return Ok(Coordination {
                _parents: parents,
                _handle: None,
            });
        }
        if !matches!(error.raw_os_error(), Some(32 | 33)) {
            return Err(error.into());
        }
        report(false);
        std::thread::sleep(Duration::from_millis(100));
    };
    let identity = native::identity(handle.raw())?;
    let mut length = 0;
    if unsafe { GetFileSizeEx(handle.raw(), &mut length) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if identity.is_directory() || identity.is_reparse() || identity.links != 1 || length != 0 {
        bail!("Recovery coordination lock is not an empty plain single-link file");
    }
    native::reject_named_streams(&lock)?;
    if let Some(targets) = targets {
        for (slot, exclusive) in super::decide::claim_slots(targets, native::invariant_uppercase)? {
            loop {
                let mut overlap: OVERLAPPED = unsafe { std::mem::zeroed() };
                overlap.Anonymous.Anonymous.Offset = slot + 1;
                if unsafe {
                    LockFileEx(
                        handle.raw(),
                        LOCKFILE_FAIL_IMMEDIATELY
                            | if exclusive {
                                LOCKFILE_EXCLUSIVE_LOCK
                            } else {
                                0
                            },
                        0,
                        1,
                        0,
                        &mut overlap,
                    )
                } != 0
                {
                    break;
                }
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() != Some(33) {
                    return Err(error.into());
                }
                report(false);
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    report(true);
    Ok(Coordination {
        _parents: parents,
        _handle: Some(handle),
    })
}
/// 同時に動かすworkerの上限（4）を数える枠。本番はプロセス共通の`GLOBAL_WORKERS`を使い、
/// テストは呼び出しごとに新しい枠を使って、並列に走る別のテストの枠を取り合わない。
pub struct WorkerPool {
    count: Mutex<usize>,
    available: Condvar,
}
impl WorkerPool {
    pub const fn new() -> Self {
        Self {
            count: Mutex::new(0),
            available: Condvar::new(),
        }
    }
}
impl Default for WorkerPool {
    fn default() -> Self {
        Self::new()
    }
}
pub static GLOBAL_WORKERS: WorkerPool = WorkerPool::new();
pub struct WorkerSlot<'a>(&'a WorkerPool);
impl<'a> WorkerSlot<'a> {
    pub fn acquire(pool: &'a WorkerPool) -> Self {
        let mut count = pool.count.lock().unwrap_or_else(|x| x.into_inner());
        while *count >= 4 {
            count = pool
                .available
                .wait(count)
                .unwrap_or_else(|x| x.into_inner());
        }
        *count += 1;
        Self(pool)
    }
}
impl Drop for WorkerSlot<'_> {
    fn drop(&mut self) {
        let mut count = self.0.count.lock().unwrap_or_else(|x| x.into_inner());
        *count -= 1;
        self.0.available.notify_one();
    }
}
