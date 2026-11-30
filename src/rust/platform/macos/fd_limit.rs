//! 削除の前にRLIMIT_NOFILEのsoft limitを引き上げる。
//!
//! 同期Trashは対象1件ごとにFDを1つ保持するため、macOSの既定soft limit（256）では
//! 契約上の上限（paths-file 256件）の要求がFD予算で拒否される。hard limitまで
//! （OPEN_MAXと`kern.maxfilesperproc`を超えない値で）1回だけ引き上げる。失敗しても
//! 処理は続け、FD不足は従来どおり何も変更せずに拒否する。

use std::sync::Once;

/// FD不足で拒否したときの案内。入力上限の文言と同じく、分けて呼び直す方法を示す。
pub(super) const SPLIT_HINT: &str = "This is a file descriptor limit, not a policy refusal: split the paths into smaller requests and run the same command once per request. Pass a parent folder once with recursive deletion only when the whole folder is authorized for deletion.";

pub(super) fn raise_nofile_limit() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = raise();
    });
}

/// `<sys/syslimits.h>`の`OPEN_MAX`。`libc`クレートはAppleのこの定数を公開していない。
const OPEN_MAX: libc::rlim_t = 10240;

/// 引き上げ先。hard limit・OPEN_MAX・`kern.maxfilesperproc`の最小値。
fn target(hard: libc::rlim_t) -> libc::rlim_t {
    let mut target = hard.min(OPEN_MAX);
    let mut value: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    let name = c"kern.maxfilesperproc";
    let found = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    } == 0;
    if found && value > 0 {
        target = target.min(value as libc::rlim_t);
    }
    target
}

fn raise() -> std::io::Result<()> {
    let mut limits: libc::rlimit = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limits) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let wanted = target(limits.rlim_max);
    if wanted <= limits.rlim_cur {
        return Ok(());
    }
    limits.rlim_cur = wanted;
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limits) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
