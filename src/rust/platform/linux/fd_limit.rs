//! 削除の前にRLIMIT_NOFILEのsoft limitをhard limitまで引き上げる。
//!
//! 同期Trashは対象ごとに親ディレクトリとO_PATHの2つのFDを全件分保持するため、
//! 既定のsoft limit（1024）では`--`の大きな要求がEMFILEで全件失敗する。1回だけ
//! 引き上げ、失敗しても処理は続ける（FD不足は従来どおり何も変更せずに拒否する）。

use std::sync::Once;

/// FD不足で拒否したときの案内。入力上限の文言と同じく、分けて呼び直す方法を示す。
pub(super) const SPLIT_HINT: &str = "This is a file descriptor limit, not a policy refusal: split the paths into smaller requests and run the same command once per request. Pass a parent folder once with recursive deletion only when the whole folder is authorized for deletion.";

pub(super) fn raise_nofile_limit() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = raise();
    });
}

fn raise() -> std::io::Result<()> {
    let mut limits: libc::rlimit = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limits) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if limits.rlim_max <= limits.rlim_cur {
        return Ok(());
    }
    limits.rlim_cur = limits.rlim_max;
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limits) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// エラーの原因にEMFILE（プロセスのFD上限）があるか。
pub(super) fn is_fd_exhausted(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::raw_os_error)
            == Some(libc::EMFILE)
    })
}
