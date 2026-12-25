use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Storage::FileSystem::{
    FILE_FLAGS_AND_ATTRIBUTES, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
};
use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SetThreadErrorMode, THREAD_ERROR_MODE,
};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW};
use windows::core::PCWSTR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Optical,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DriveInfo {
    pub path: PathBuf,
    /// "System (C:)"
    pub name: String,
    pub kind: DriveKind,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

impl DriveInfo {
    pub fn usage_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        let used = self.total_bytes.saturating_sub(self.free_bytes);
        (used as f64 / self.total_bytes as f64) as f32
    }

    /// Explorer turns the bar red when less than a tenth is free.
    pub fn is_nearly_full(&self) -> bool {
        self.usage_ratio() > 0.9
    }
}

/// Names of the drives seen last, so titles never have to touch a (possibly sleeping) disk.
static NAMES: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

pub fn known_display_name(root: &Path) -> Option<String> {
    let names = NAMES.lock().ok()?;
    names
        .iter()
        .find(|(path, _)| path.as_os_str().eq_ignore_ascii_case(root.as_os_str()))
        .map(|(_, name)| name.clone())
}

fn display_name(wide_root: &[u16], fallback: &str) -> String {
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide_root.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        )
    };
    let name = { info.szDisplayName };
    let len = name.iter().position(|&c| c == 0).unwrap_or(0);
    if ok == 0 || len == 0 {
        fallback.to_owned()
    } else {
        String::from_utf16_lossy(&name[..len])
    }
}

/// All drives. Can take a while with network or empty optical drives: call off the UI thread.
pub fn list_drives() -> Vec<DriveInfo> {
    // Without this, Windows may ask to insert a disk.
    let mut old_mode = THREAD_ERROR_MODE(0);
    let _ = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut old_mode)) };

    let mask = unsafe { GetLogicalDrives() };
    let drives: Vec<DriveInfo> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| {
            let letter = (b'A' + i) as char;
            let root = format!("{letter}:\\");
            let wide = crate::windows::com::wide(&root);
            let kind = match unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } {
                2 => DriveKind::Removable,
                3 => DriveKind::Fixed,
                4 => DriveKind::Network,
                5 => DriveKind::Optical,
                _ => DriveKind::Other,
            };
            let (mut free, mut total) = (0, 0);
            let space = unsafe {
                GetDiskFreeSpaceExW(
                    PCWSTR(wide.as_ptr()),
                    Some(&mut free),
                    Some(&mut total),
                    None,
                )
            };
            if space.is_err() {
                (free, total) = (0, 0);
            }
            DriveInfo {
                name: display_name(&wide, &format!("Drive ({letter}:)")),
                path: PathBuf::from(root),
                kind,
                total_bytes: total,
                free_bytes: free,
            }
        })
        .collect();

    let _ = unsafe { SetThreadErrorMode(old_mode, None) };
    if let Ok(mut names) = NAMES.lock() {
        *names = drives
            .iter()
            .map(|d| (d.path.clone(), d.name.clone()))
            .collect();
    }
    drives
}
