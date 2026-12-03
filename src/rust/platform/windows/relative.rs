//! 保持した親handleからの相対openで子を開く。
//!
//! ツリーの捕捉・削除で、子ごとにルートからのパスを辿り直さないために使う。
//! 名前は完全一致で開く（`OBJ_CASE_INSENSITIVE`を付けないため、大文字と小文字を区別する
//! フォルダーの兄弟を取り違えない）。リンクは`FILE_OPEN_REPARSE_POINT`でリンク自体を開き、
//! 決して中へ降りない。
use super::{OwnedHandle, PinnedFile, security};
use anyhow::{Context, Result, bail};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;

const FILE_OPEN: u32 = 1;
const FILE_DIRECTORY_FILE: u32 = 0x0000_0001;
const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x0000_0020;
const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
const FILE_OPEN_FOR_BACKUP_INTENT: u32 = 0x0000_4000;
const FILE_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// 子の名前として受理できるか。区切り・コロン・NUL・空・`.`・`..`は相対openの名前にできない。
fn check_leaf(name: &str) -> Result<()> {
    if name.is_empty() || name.contains(['\\', '/', ':', '\0']) || matches!(name, "." | "..") {
        bail!("Invalid relative entry name");
    }
    Ok(())
}

/// `parent`の直下の`name`を開く。`dir`は期待する種別（列挙した属性の
/// `FILE_ATTRIBUTE_DIRECTORY`）で、違えばopenが失敗する。返す`PinnedFile`の`path`は
/// `parent.path.join(name)`。`parent`はこのopenが終わるまで有効でなければならない。
pub fn open_relative(
    parent: &PinnedFile,
    name: &str,
    access: u32,
    share: u32,
    dir: bool,
) -> Result<PinnedFile> {
    check_leaf(name)?;
    let mut wide_name: Vec<u16> = name.encode_utf16().collect();
    let bytes = wide_name.len() * 2;
    let mut unicode = security::UnicodeString {
        length: bytes
            .try_into()
            .context("Relative entry name is too long")?,
        maximum_length: bytes
            .try_into()
            .context("Relative entry name is too long")?,
        buffer: wide_name.as_mut_ptr(),
    };
    let mut attributes = security::ObjectAttributes {
        length: size_of::<security::ObjectAttributes>() as u32,
        root: parent.raw(),
        name: &mut unicode,
        attributes: 0,
        security: null_mut(),
        qos: null_mut(),
    };
    let options = FILE_OPEN_REPARSE_POINT
        | FILE_OPEN_FOR_BACKUP_INTENT
        | FILE_SYNCHRONOUS_IO_NONALERT
        | if dir {
            FILE_DIRECTORY_FILE
        } else {
            FILE_NON_DIRECTORY_FILE
        };
    let mut handle = null_mut();
    let mut status: security::IoStatusBlock = unsafe { zeroed() };
    let code = unsafe {
        security::NtCreateFile(
            &mut handle,
            access | SYNCHRONIZE,
            &mut attributes,
            &mut status,
            null(),
            0,
            share,
            FILE_OPEN,
            options,
            null(),
            0,
        )
    };
    let path = parent.path.join(name);
    if code < 0 {
        let os = unsafe { security::RtlNtStatusToDosError(code) } as i32;
        return Err(
            anyhow::Error::from(std::io::Error::from_raw_os_error(os)).context(format!(
                "Cannot open fixed relative entry {}",
                path.display()
            )),
        );
    }
    let owned = unsafe { OwnedHandle::from_raw(handle) }?;
    PinnedFile::from_handle(path, owned)
}
