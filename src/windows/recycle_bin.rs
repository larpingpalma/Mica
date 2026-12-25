//! The Recycle Bin: what is in it, and commands that only work there.
//!
//! Windows keeps a deleted item as `$R123456.txt` in a hidden folder of its drive. Next to it,
//! `$I123456.txt` remembers the original path, the size and when it was deleted.

use super::com::{Pidl, item_name, item_path, shell_item, system_time};
use super::format;
use super::quick_access::children;
use crate::error::{MicaError, MicaResult};
use crate::filesystem::metadata::{FileEntry, build_file_entry};
use std::collections::HashSet;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, BHID_SFUIObject, FOLDERID_RecycleBinFolder, IContextMenu, IEnumShellItems,
    IShellItem, KF_FLAG_DEFAULT, SHCreateShellItemArrayFromIDLists, SHERB_NOCONFIRMATION,
    SHEmptyRecycleBinW, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY,
};
use windows::core::{PCWSTR, Result};

/// What the Recycle Bin knows about an item, besides the item itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Recycled {
    pub original: PathBuf,
    /// The folder it was deleted from.
    pub folder: String,
    pub deleted: Option<SystemTime>,
    pub deleted_str: String,
}

fn folder() -> Result<IShellItem> {
    unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }
}

/// Whether this is where the Recycle Bin keeps an item: `C:\$Recycle.Bin\S-1-5-…\$R123456.txt`.
pub fn is_stored(path: &Path) -> bool {
    let parts: Vec<Component> = path.components().collect();
    matches!(
        parts.as_slice(),
        [Component::Prefix(_), Component::RootDir, Component::Normal(bin), _, Component::Normal(name)]
            if bin.eq_ignore_ascii_case("$Recycle.Bin")
                && name.to_string_lossy().to_uppercase().starts_with("$R")
    )
}

/// The original path, size and time of deletion from the contents of an `$I` file.
pub fn parse_info(bytes: &[u8]) -> Option<(PathBuf, u64, Option<SystemTime>)> {
    let number = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    // Windows 10 replaced the fixed 260 characters by a length and as many as needed.
    let name = match number(0)? {
        1 => bytes.get(24..)?,
        2 => bytes.get(28..)?,
        _ => return None,
    };
    let units: Vec<u16> = name
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|&c| c != 0)
        .collect();
    let path = PathBuf::from(OsString::from_wide(&units));
    path.file_name()?;
    Some((path, number(8)?, system_time(number(16)?)))
}

pub fn info_file(stored: &Path) -> Option<PathBuf> {
    let name = stored.file_name()?.to_str()?;
    Some(stored.with_file_name(format!("$I{}", name.get(2..)?)))
}

/// Remove what is remembered about items that are gone. Windows leaves it behind, including
/// their names and folders.
pub fn forget(stored: &[PathBuf]) {
    for path in stored {
        if is_stored(path)
            && let Err(e) = path.symlink_metadata()
            && e.kind() == std::io::ErrorKind::NotFound
            && let Some(info) = info_file(path)
        {
            let _ = std::fs::remove_file(info);
        }
    }
}

fn entry(item: &IShellItem) -> Option<FileEntry> {
    let stored = item_path(item)?;
    let metadata = stored.symlink_metadata().ok()?;
    let info = info_file(&stored)
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| parse_info(&bytes));
    let (original, size, deleted) = match info {
        Some(info) => info,
        None => {
            let name = item_name(item, SIGDN_NORMALDISPLAY)?;
            (PathBuf::from(name), metadata.len(), None)
        }
    };
    let mut entry = build_file_entry(original.clone(), &metadata);
    entry.path = stored;
    // Unlike anywhere else, the size of folders is known here.
    entry.size = size;
    entry.size_str = format::byte_size(size);
    entry.recycled = Some(Box::new(Recycled {
        folder: original
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        original,
        deleted,
        deleted_str: format::date_time(deleted),
    }));
    Some(entry)
}

/// Hand everything in the Recycle Bin to `visit`, until it returns false.
pub fn visit(mut visit: impl FnMut(FileEntry) -> bool) -> MicaResult<()> {
    let bin = folder().map_err(|e| MicaError::Win32(e.message()))?;
    for item in children(&bin) {
        if let Some(entry) = entry(&item)
            && !visit(entry)
        {
            break;
        }
    }
    Ok(())
}

pub fn has_items() -> bool {
    let first = || unsafe {
        let list: IEnumShellItems = folder()?.BindToHandler(None, &BHID_EnumItems)?;
        let mut next = [None];
        list.Next(&mut next, None)?;
        Ok::<bool, windows::core::Error>(next[0].is_some())
    };
    first().unwrap_or(false)
}

/// The items as the Recycle Bin sees them, which is what makes restoring possible. Items that
/// are no longer there are left out.
pub fn find(stored: &[PathBuf]) -> Vec<(PathBuf, IShellItem)> {
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let wanted: HashSet<String> = stored.iter().map(|p| key(p)).collect();
    let Ok(bin) = folder() else {
        return Vec::new();
    };
    children(&bin)
        .into_iter()
        .filter_map(|item| Some((item_path(&item)?, item)))
        .filter(|(path, _)| wanted.contains(&key(path)))
        .collect()
}

pub fn context_menu(stored: &[PathBuf]) -> Result<IContextMenu> {
    let pidls = find(stored)
        .iter()
        .map(|(_, item)| Pidl::of(item))
        .collect::<Result<Vec<_>>>()?;
    let raw: Vec<_> = pidls.iter().map(Pidl::as_ptr).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&raw)?.BindToHandler(None, &BHID_SFUIObject) }
}

/// Delete everything for good, without asking.
pub fn empty(owner: Option<isize>) -> MicaResult<()> {
    if !has_items() {
        return Ok(());
    }
    let owner = owner.map(|hwnd| HWND(hwnd as *mut _));
    unsafe { SHEmptyRecycleBinW(owner, PCWSTR::null(), SHERB_NOCONFIRMATION) }
        .map_err(|e| MicaError::FileOperation(e.message()))
}

/// The names under which the Recycle Bin can be typed into the address bar.
pub fn is_address(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    let text = text.strip_prefix("shell:").unwrap_or(&text);
    matches!(
        text,
        "recycle bin" | "recyclebinfolder" | "::{645ff040-5081-101b-9f08-00aa002f954e}"
    ) || shell_name().is_some_and(|name| name == text)
}

/// "Papierkorb", "Corbeille", …
fn shell_name() -> Option<String> {
    let bin = shell_item("shell:RecycleBinFolder").ok()?;
    let name = item_name(&bin, SIGDN_NORMALDISPLAY)?;
    Some(name.to_string_lossy().to_lowercase())
}
