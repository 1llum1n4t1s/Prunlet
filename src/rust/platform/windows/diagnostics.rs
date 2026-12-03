//! 削除拒否後だけ、Restart Managerで対象を使用中のプロセスの現在値を観測する。
//! 終了・再削除・リンク先走査・プロセスやモジュールの走査は行わない。
use super::{PinnedFile, path, wide};
use crate::files::decide::Holder;
use anyhow::{Result, bail};
use std::{
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::ERROR_MORE_DATA, Storage::FileSystem::FILE_READ_ATTRIBUTES,
    System::RestartManager::*,
};

/// 照会する保持元の上限。
const HOLDER_LIMIT: usize = 8;
/// Restart Managerが返せる一覧の上限（超えたら照会を諦める）。
const LIST_LIMIT: u32 = 4096;

/// 対象を使用中のプロセスを返す。照会しなかった場合・できなかった場合は理由をErrで返す。
pub(crate) fn lock_holders(target: &Path) -> Result<Vec<Holder>> {
    let identity = PinnedFile::open(target, FILE_READ_ATTRIBUTES, 7)?.identity()?;
    if identity.is_reparse() {
        bail!("link targets were not inspected");
    }
    if identity.is_directory() {
        bail!("file-handle owners inside directories are not enumerated");
    }
    // Restart Managerへは`\\?\`なしの名前で渡るため、Win32の名前変換で変わる名前
    // （末尾の`.`・空白など。外部入力用の規則が拒否する名前）は別の実体の保持元を返しうる。照会しない。
    if path::absolute(target).is_err() {
        bail!("Restart Manager skipped: the name changes under Win32 normalization");
    }
    restart_manager(target)
}

/// Restart Managerのセッション。破棄時に終了する。
struct Session(u32);
impl Session {
    fn start() -> Result<Self> {
        let mut session = 0;
        let mut key = [0u16; 33];
        check(unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) })?;
        Ok(Self(session))
    }
    fn register(&self, target: &Path) -> Result<()> {
        let name = wide(target.as_os_str())?;
        let paths = [name.as_ptr()];
        check(unsafe { RmRegisterResources(self.0, 1, paths.as_ptr(), 0, null(), 0, null()) })
    }
    /// 登録した資源を使用中のプロセス一覧。
    fn list(&self) -> Result<Vec<RM_PROCESS_INFO>> {
        let mut needed = 0;
        let mut count = 0;
        let mut reasons = 0;
        let status =
            unsafe { RmGetList(self.0, &mut needed, &mut count, null_mut(), &mut reasons) };
        if status == 0 {
            return Ok(vec![]);
        }
        if status != ERROR_MORE_DATA {
            return check(status).map(|()| vec![]);
        }
        if needed == 0 || needed > LIST_LIMIT {
            bail!("Restart Manager process list exceeds its limit");
        }
        let mut entries: Vec<RM_PROCESS_INFO> =
            vec![unsafe { std::mem::zeroed() }; needed as usize];
        count = needed;
        check(unsafe {
            RmGetList(
                self.0,
                &mut needed,
                &mut count,
                entries.as_mut_ptr(),
                &mut reasons,
            )
        })?;
        entries.truncate(count as usize);
        Ok(entries)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            RmEndSession(self.0);
        }
    }
}
fn check(status: u32) -> Result<()> {
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32).into())
    }
}
fn holder_of(entry: &RM_PROCESS_INFO) -> Result<Holder> {
    let n = entry
        .strAppName
        .iter()
        .position(|&x| x == 0)
        .unwrap_or(entry.strAppName.len());
    Ok(Holder {
        pid: entry.Process.dwProcessId,
        name: String::from_utf16(&entry.strAppName[..n])?,
    })
}
fn restart_manager(target: &Path) -> Result<Vec<Holder>> {
    let session = Session::start()?;
    session.register(target)?;
    session
        .list()?
        .iter()
        .filter(|entry| entry.Process.dwProcessId != std::process::id())
        .take(HOLDER_LIMIT)
        .map(holder_of)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 末尾が`.`の名前は通常のWin32パスでは辿れないため、`\\?\`付きの絶対パスで確実に片付ける。
    struct RemoveVerbatim(std::path::PathBuf);
    impl Drop for RemoveVerbatim {
        fn drop(&mut self) {
            let result = std::fs::remove_dir_all(format!(r"\\?\{}", self.0.display()));
            if let Err(error) = result {
                // テストが失敗している最中の二重panicは避ける。
                if !std::thread::panicking() {
                    panic!("fixture cleanup failed: {error}");
                }
            }
        }
    }

    /// 末尾が`.`の名前は、Win32の名前変換で別の実体（`foo.`に対する`foo`）を指すため、
    /// Restart Managerを照会せず、照会しなかった理由を返す。
    #[test]
    fn restart_manager_is_skipped_for_names_changed_by_win32_normalization() {
        let base = std::env::temp_dir().join(format!(
            "prunlet-diagnostics-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir(&base).unwrap();
        let _cleanup = RemoveVerbatim(base.clone());
        let dotted = base.join("foo.");
        std::fs::write(format!(r"\\?\{}", dotted.display()), b"x").unwrap();
        let error = lock_holders(&dotted).unwrap_err().to_string();
        assert!(error.contains("Restart Manager skipped"), "{error}");
        let plain = base.join("foo");
        std::fs::write(&plain, b"x").unwrap();
        // 通常の名前は照会へ進む（Restart Managerが使えない環境では別の理由のErrになり得る）。
        if let Err(error) = lock_holders(&plain) {
            assert!(!error.to_string().contains("skipped"), "{error}");
        }
    }
}
