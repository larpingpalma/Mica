//! Small helpers shared by the shell integration modules.

use std::ffi::OsStr;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, IDataObject,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, BHID_SFUIObject, IContextMenu, ILFree, IShellItem, IShellItemArray,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHGetIDListFromObject,
    SHParseDisplayName, SIGDN, SIGDN_FILESYSPATH,
};
use windows::core::{PCWSTR, PWSTR, Result};

/// Null-terminated UTF-16, lossless for any Windows path.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Copy and free a string that a COM call allocated.
pub fn take_pwstr(p: PWSTR) -> std::ffi::OsString {
    if p.is_null() {
        return Default::default();
    }
    unsafe {
        let s = std::ffi::OsString::from_wide(p.as_wide());
        CoTaskMemFree(Some(p.0 as *const core::ffi::c_void));
        s
    }
}

/// Joins this thread to a single-threaded apartment for as long as the guard lives.
pub struct ComApartment(bool);

impl ComApartment {
    pub fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self(hr.is_ok())
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Run shell work on its own COM thread so a slow drive or handler never blocks the window.
pub fn spawn_sta(name: &str, work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let _com = ComApartment::new();
            work();
        });
}

/// An owned absolute item ID list.
pub struct Pidl(*mut ITEMIDLIST);

impl Pidl {
    pub fn parse(name: impl AsRef<OsStr>) -> Result<Self> {
        let name = wide(name);
        let mut pidl = std::ptr::null_mut();
        unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut pidl, 0, None)? };
        Ok(Self(pidl))
    }

    pub fn of(item: &IShellItem) -> Result<Self> {
        unsafe { SHGetIDListFromObject(item) }.map(Self)
    }

    pub fn as_ptr(&self) -> *const ITEMIDLIST {
        self.0
    }
}

impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}

pub fn shell_item(name: impl AsRef<OsStr>) -> Result<IShellItem> {
    let name = wide(name);
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }
}

pub fn shell_item_array(paths: &[PathBuf]) -> Result<IShellItemArray> {
    let pidls = paths.iter().map(Pidl::parse).collect::<Result<Vec<_>>>()?;
    let raw: Vec<_> = pidls.iter().map(Pidl::as_ptr).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&raw) }
}

pub fn data_object(paths: &[PathBuf]) -> Result<IDataObject> {
    unsafe { shell_item_array(paths)?.BindToHandler(None, &BHID_DataObject) }
}

pub fn item_context_menu(paths: &[PathBuf]) -> Result<IContextMenu> {
    unsafe { shell_item_array(paths)?.BindToHandler(None, &BHID_SFUIObject) }
}

pub fn item_name(item: &IShellItem, kind: SIGDN) -> Option<std::ffi::OsString> {
    unsafe { item.GetDisplayName(kind).ok().map(take_pwstr) }
}

pub fn item_path(item: &IShellItem) -> Option<PathBuf> {
    item_name(item, SIGDN_FILESYSPATH).map(PathBuf::from)
}

/// Windows counts in steps of 100 ns since 1601.
pub fn system_time(ticks: u64) -> Option<SystemTime> {
    let since_1970 = ticks.checked_sub(116_444_736_000_000_000)?;
    Some(
        UNIX_EPOCH
            + Duration::new(
                since_1970 / 10_000_000,
                (since_1970 % 10_000_000) as u32 * 100,
            ),
    )
}

/// Same file or folder, ignoring case like Windows does.
pub fn same_path(a: &Path, b: &Path) -> bool {
    a == b
        || a.as_os_str().to_string_lossy().to_lowercase()
            == b.as_os_str().to_string_lossy().to_lowercase()
}
