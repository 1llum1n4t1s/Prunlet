//! 昇格起動の許可リスト（規則 E1）。本人が `HKLM\SOFTWARE\Prunlet\Hook` の `ElevatedExecutables`（REG_MULTI_SZ）へ登録した
//! 実行ファイルだけを読む。管理者でなければ書けない場所なので、書き込み用の CLI は持たない。
//! 読めない・形が不正な場合は空（昇格起動を許さない側）にする。項目の有効性は `powershell/admin.rs` が検査する。

/// 登録済みの実行ファイルの一覧。Windows 以外は常に空
#[cfg(windows)]
pub fn registered() -> Vec<String> {
    read().unwrap_or_default()
}

#[cfg(not(windows))]
pub fn registered() -> Vec<String> {
    Vec::new()
}

/// 値の大きさの上限（UTF-16 の語ではなくバイト）。これを超える登録は不正として空にする
#[cfg(windows)]
const MAX_BYTES: u32 = 1 << 20;

#[cfg(windows)]
fn read() -> Option<Vec<String>> {
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Registry::*;
    let subkey: Vec<u16> = r"SOFTWARE\Prunlet\Hook".encode_utf16().chain([0]).collect();
    let name: Vec<u16> = "ElevatedExecutables".encode_utf16().chain([0]).collect();
    let flags = RRF_RT_REG_MULTI_SZ | RRF_SUBKEY_WOW6464KEY;
    let mut size = 0u32;
    // SAFETY: subkey・name は NUL 終端、size は有効な書き込み先（データ先は null で大きさだけ問う）
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            name.as_ptr(),
            flags,
            null_mut(),
            null_mut(),
            &mut size,
        )
    };
    if status != 0 || size == 0 || size > MAX_BYTES {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let mut got = size;
    // SAFETY: buf は size バイト以上の書き込み先で、got はその大きさを指す
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            name.as_ptr(),
            flags,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut got,
        )
    };
    if status != 0 {
        return None;
    }
    buf.truncate(got as usize / 2);
    Some(parse_multi_sz(&buf))
}

/// REG_MULTI_SZ（NUL 区切り）を文字列へ分ける。空の項目と、UTF-16 として不正な項目は読み飛ばす
#[cfg(windows)]
fn parse_multi_sz(buf: &[u16]) -> Vec<String> {
    buf.split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .filter_map(|s| String::from_utf16(s).ok())
        .collect()
}
