//! 接続した相手（常駐 pwsh のサーバー）が自分と同じユーザーのプロセスかの確認。
//! パイプ名は予測できるため、先に同名のパイプ・ソケットを作った別ユーザーのプロセスが「問題なし」を返せないよう、
//! 接続後にサーバー側の本人確認をする。確認できなければ偽サーバーとして扱い、解析失敗（S11）の拒否経路へ乗せる。

/// 接続の相手のアカウント（Windows は SID 文字列、Unix は uid）が `account` と一致するか。取得できなければ false
pub fn is_account<S: Peer>(stream: &S, account: &str) -> bool {
    stream.account().is_some_and(|peer| peer == account)
}

/// 相手のアカウントを返せる接続
pub trait Peer {
    fn account(&self) -> Option<String>;
}

#[cfg(windows)]
impl Peer for std::fs::File {
    fn account(&self) -> Option<String> {
        use std::os::windows::io::AsRawHandle;
        let pid = server_pid(self.as_raw_handle())?;
        process_user_sid(pid)
    }
}

#[cfg(windows)]
fn server_pid(pipe: std::os::windows::io::RawHandle) -> Option<u32> {
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    let mut pid = 0u32;
    // SAFETY: pipe は生きている File のハンドルで、pid は書き込み先として有効
    (unsafe { GetNamedPipeServerProcessId(pipe, &mut pid) } != 0).then_some(pid)
}

/// プロセスのトークンのユーザー SID。開けない・読めないなら None
#[cfg(windows)]
fn process_user_sid(pid: u32) -> Option<String> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: 戻り値は null か、この関数が所有するハンドル（OwnedHandle が閉じる）
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    token_user_sid(&process)
}

#[cfg(windows)]
fn token_user_sid(process: &std::os::windows::io::OwnedHandle) -> Option<String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::OpenProcessToken;
    let mut raw = std::ptr::null_mut();
    // SAFETY: process は有効なハンドルで、raw は書き込み先として有効
    if unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut raw) } == 0 {
        return None;
    }
    // SAFETY: OpenProcessToken が成功して返した、この関数が所有するハンドル
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    user_sid_string(&token)
}

#[cfg(windows)]
fn user_sid_string(token: &std::os::windows::io::OwnedHandle) -> Option<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_USER, TokenUser};
    let mut length = 0u32;
    // SAFETY: 長さの問い合わせ（バッファなし）
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if length == 0 || length > 65536 {
        return None;
    }
    // u64 の列にしてアラインメントを揃える
    let mut buffer = vec![0u64; (length as usize).div_ceil(8)];
    // SAFETY: buffer は length バイト以上
    let ok = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    };
    // SAFETY: 成功したので buffer の先頭は TOKEN_USER で、SID は buffer の中を指す
    (ok != 0)
        .then(|| unsafe { sid_to_string((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid) })
        .flatten()
}

/// # Safety
/// `sid` は有効な SID を指す
#[cfg(windows)]
unsafe fn sid_to_string(sid: windows_sys::Win32::Security::PSID) -> Option<String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    let mut text: *mut u16 = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 || text.is_null() {
        return None;
    }
    // SAFETY: text は NUL 終端の UTF-16 で、LocalFree で解放する
    let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    let out = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    unsafe { LocalFree(text.cast()) };
    Some(out)
}

#[cfg(unix)]
impl Peer for std::os::unix::net::UnixStream {
    fn account(&self) -> Option<String> {
        use std::os::fd::AsRawFd;
        peer_uid(self.as_raw_fd()).map(|uid| uid.to_string())
    }
}

#[cfg(target_os = "linux")]
fn peer_uid(fd: std::os::fd::RawFd) -> Option<u32> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: cred・len は getsockopt の書き込み先として有効
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    (rc == 0).then_some(cred.uid)
}

#[cfg(target_os = "macos")]
fn peer_uid(fd: std::os::fd::RawFd) -> Option<u32> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: uid・gid は書き込み先として有効
    (unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } == 0).then_some(uid)
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn peer_uid(_fd: std::os::fd::RawFd) -> Option<u32> {
    None
}
