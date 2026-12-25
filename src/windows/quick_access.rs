//! Quick access (Home) and cloud folders, shared with File Explorer.

use super::com::{item_name, item_path, same_path, shell_item, wide};
use super::native_menu;
use super::registry;
use super::shell_image::ImageSource;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, BHID_SFUIObject, IContextMenu, IEnumShellItems, IShellItem, IShellItem2,
    SIGDN_NORMALDISPLAY,
};
use windows::core::{Interface, PCWSTR, Result};

const QUICK_ACCESS: &str = "shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}";

#[derive(Debug, Clone, PartialEq)]
pub struct QuickItem {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub pinned: bool,
    pub accessed: Option<SystemTime>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CloudFolder {
    pub name: String,
    pub path: PathBuf,
    pub icon: ImageSource,
}

/// The items directly inside a shell folder.
pub fn children(folder: &IShellItem) -> Vec<IShellItem> {
    let mut out = Vec::new();
    unsafe {
        let Ok(list) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else {
            return out;
        };
        loop {
            let mut next = [None];
            if list.Next(&mut next, None).is_err() {
                break;
            }
            match next[0].take() {
                Some(item) => out.push(item),
                None => break,
            }
        }
    }
    out
}

fn property_key(name: &str) -> Option<PROPERTYKEY> {
    let name = wide(name);
    let mut key = PROPERTYKEY::default();
    unsafe { PSGetPropertyKeyFromName(PCWSTR(name.as_ptr()), &mut key).ok()? };
    Some(key)
}

fn read_time(item: &IShellItem2, key: Option<&PROPERTYKEY>) -> Option<SystemTime> {
    let ft = unsafe { item.GetFileTime(key?).ok()? };
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    let since_1970 = ticks.checked_sub(116_444_736_000_000_000)?;
    Some(UNIX_EPOCH + Duration::from_nanos(since_1970 * 100))
}

/// Pinned and frequent folders, then recent and favourite files.
pub fn list() -> Vec<QuickItem> {
    let Ok(home) = shell_item(QUICK_ACCESS) else {
        return Vec::new();
    };
    let pinned_key = property_key("System.Home.IsPinned");
    let accessed_key = property_key("System.DateAccessed");
    children(&home)
        .into_iter()
        .filter_map(|item| {
            let path = item_path(&item)?;
            let name = item_name(&item, SIGDN_NORMALDISPLAY)?;
            let attributes = unsafe { item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).ok()? };
            // Zip files are folders and streams at once. They are files here.
            let is_dir = attributes.contains(SFGAO_FOLDER) && !attributes.contains(SFGAO_STREAM);
            let item2 = item.cast::<IShellItem2>().ok();
            let pinned = item2
                .as_ref()
                .zip(pinned_key.as_ref())
                .and_then(|(i, key)| unsafe { i.GetBool(key).ok() })
                .is_some_and(|b| b.as_bool());
            Some(QuickItem {
                name: name.to_string_lossy().into_owned(),
                accessed: item2.and_then(|i| read_time(&i, accessed_key.as_ref())),
                path,
                is_dir,
                pinned,
            })
        })
        .collect()
}

pub fn pin(path: &Path) -> Result<()> {
    native_menu::invoke_on(&[path.to_path_buf()], 0, "pintohome")
}

/// Unpin a folder, or remove a frequent folder or recent file from the list.
pub fn remove(path: &Path) -> Result<()> {
    let home = shell_item(QUICK_ACCESS)?;
    for item in children(&home) {
        if !item_path(&item).is_some_and(|p| same_path(&p, path)) {
            continue;
        }
        let menu: IContextMenu = unsafe { item.BindToHandler(None, &BHID_SFUIObject)? };
        // Which of the two exists depends on whether the item is pinned.
        return native_menu::invoke_verb(&menu, 0, "unpinfromhome")
            .or_else(|_| native_menu::invoke_verb(&menu, 0, "removefromhome"));
    }
    Ok(())
}

/// Folders that OneDrive, Proton Drive, iCloud and others add to the navigation pane.
pub fn cloud_folders() -> Vec<CloudFolder> {
    const NAMESPACE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace";
    registry::subkeys(HKEY_CURRENT_USER, NAMESPACE)
        .into_iter()
        .filter(|clsid| {
            let key = format!(r"Software\Classes\CLSID\{clsid}");
            registry::read_u32(HKEY_CURRENT_USER, &key, "System.IsPinnedToNameSpaceTree")
                .is_some_and(|v| v != 0)
        })
        .filter_map(|clsid| {
            let item = shell_item(format!("shell:::{clsid}")).ok()?;
            let path = item_path(&item)?;
            let name = item_name(&item, SIGDN_NORMALDISPLAY)?;
            path.is_dir().then(|| CloudFolder {
                name: name.to_string_lossy().into_owned(),
                path,
                icon: ImageSource::Shell(format!("::{clsid}").into()),
            })
        })
        .collect()
}
