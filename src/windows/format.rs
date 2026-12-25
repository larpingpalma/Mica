//! Sizes, dates and type names formatted by Windows itself, so they follow the user's locale
//! and match File Explorer exactly.

use super::com::wide;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};
use windows::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, StrCmpLogicalW,
    StrFormatByteSizeW,
};
use windows::core::PCWSTR;

fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// "379 bytes", "133 KB", "34.2 GB".
pub fn byte_size(bytes: u64) -> String {
    let mut buf = [0u16; 64];
    unsafe {
        let _ = StrFormatByteSizeW(i64::try_from(bytes).unwrap_or(i64::MAX), &mut buf);
    }
    from_wide(&buf)
}

fn local_time(time: SystemTime) -> Option<SYSTEMTIME> {
    const EPOCH_DIFFERENCE: u64 = 116_444_736_000_000_000;
    let since = time.duration_since(UNIX_EPOCH).ok()?;
    let ticks =
        EPOCH_DIFFERENCE + since.as_secs() * 10_000_000 + u64::from(since.subsec_nanos()) / 100;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local).ok()?;
    }
    Some(local)
}

fn format_time(time: SystemTime) -> Option<String> {
    let local = local_time(time)?;
    let mut date = [0u16; 96];
    let mut clock = [0u16; 48];
    unsafe {
        GetDateFormatEx(
            PCWSTR::null(),
            DATE_SHORTDATE,
            Some(&local),
            PCWSTR::null(),
            Some(&mut date),
            PCWSTR::null(),
        );
        GetTimeFormatEx(
            PCWSTR::null(),
            TIME_NOSECONDS,
            Some(&local),
            PCWSTR::null(),
            Some(&mut clock),
        );
    }
    Some(format!("{} {}", from_wide(&date), from_wide(&clock)))
}

/// Short date and time in the user's format, e.g. "12/24/2026 23:04".
pub fn date_time(time: Option<SystemTime>) -> String {
    time.and_then(format_time).unwrap_or_default()
}

/// The type name Windows shows for an extension, e.g. "Text Document".
pub fn type_name(extension: &str, is_dir: bool) -> Arc<str> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<str>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = if is_dir { "\\" } else { extension };
    if let Some(name) = cache.lock().ok().and_then(|c| c.get(key).cloned()) {
        return name;
    }

    let (query, attributes) = if is_dir {
        ("folder".to_owned(), FILE_ATTRIBUTE_DIRECTORY)
    } else if extension.is_empty() {
        ("file".to_owned(), FILE_ATTRIBUTE_NORMAL)
    } else {
        (format!("file.{extension}"), FILE_ATTRIBUTE_NORMAL)
    };
    let query = wide(query);
    let mut info = SHFILEINFOW::default();
    unsafe {
        SHGetFileInfoW(
            PCWSTR(query.as_ptr()),
            attributes,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        );
    }
    let mut name = from_wide(&{ info.szTypeName });
    if name.is_empty() {
        name = match (is_dir, extension) {
            (true, _) => "File folder".to_owned(),
            (false, "") => "File".to_owned(),
            (false, ext) => format!("{} File", ext.to_uppercase()),
        };
    }
    let name: Arc<str> = name.into();
    if let Ok(mut c) = cache.lock() {
        c.insert(key.to_owned(), name.clone());
    }
    name
}

/// Compare null-terminated names the way Explorer sorts them ("file2" before "file10").
pub fn compare_names(a: &[u16], b: &[u16]) -> std::cmp::Ordering {
    debug_assert!(a.last() == Some(&0) && b.last() == Some(&0));
    unsafe { StrCmpLogicalW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr())) }.cmp(&0)
}
