use crate::error::{MicaError, MicaResult};
use crate::filesystem::metadata::{FileEntry, SortColumn, SortConfig, build_file_entry};
use crate::filesystem::places;
use crate::windows::com::{item_name, shell_item, wide};
use crate::windows::format;
use crate::windows::quick_access::children;
use crate::windows::recycle_bin;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::{SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY};

pub fn is_visible(entry: &FileEntry, show_hidden: bool) -> bool {
    !entry.is_protected() && (show_hidden || !entry.is_hidden())
}

pub fn read_directory(path: &Path, show_hidden: bool) -> MicaResult<Vec<FileEntry>> {
    let mut entries = Vec::new();
    visit_directory(path, show_hidden, |entry| {
        entries.push(entry);
        true
    })?;
    Ok(entries)
}

/// Hand every visible entry of a folder to `visit`, until it returns false.
pub fn visit_directory(
    path: &Path,
    show_hidden: bool,
    mut visit: impl FnMut(FileEntry) -> bool,
) -> MicaResult<()> {
    if places::is_recycle_bin(path) {
        // Emptying it deletes hidden items too, so nobody should miss them.
        return recycle_bin::visit(|entry| !is_visible(&entry, true) || visit(entry));
    }
    if places::is_network(path) || places::is_network_server(path) {
        for entry in network_children(path)? {
            if !visit(entry) {
                break;
            }
        }
        return Ok(());
    }
    let items = std::fs::read_dir(path).map_err(|e| MicaError::from_io(path, e))?;
    for item in items.flatten() {
        let Ok(metadata) = item.metadata() else {
            continue;
        };
        let entry = build_file_entry(item.path(), &metadata);
        if is_visible(&entry, show_hidden) && !visit(entry) {
            break;
        }
    }
    Ok(())
}

/// Computers in the network, or the shared folders of one computer.
fn network_children(path: &Path) -> MicaResult<Vec<FileEntry>> {
    let folder = if places::is_network(path) {
        shell_item("::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}")
    } else {
        shell_item(path)
    }
    .map_err(|_| MicaError::Unavailable(path.to_path_buf()))?;
    Ok(children(&folder)
        .iter()
        .filter_map(|item| {
            let target = PathBuf::from(item_name(item, SIGDN_DESKTOPABSOLUTEPARSING)?);
            // Routers and media devices show up too, but there is nothing to browse there.
            if !target.to_string_lossy().starts_with(r"\\") {
                return None;
            }
            let name = item_name(item, SIGDN_NORMALDISPLAY)?;
            Some(FileEntry {
                name_wide: wide(&name),
                name: name.to_string_lossy().into_owned(),
                extension: String::new(),
                is_dir: true,
                attributes: 0x4, // has an icon of its own
                size: 0,
                modified: None,
                created: None,
                created_str: String::new(),
                file_type: format::type_name("", true),
                modified_str: String::new(),
                size_str: String::new(),
                recycled: None,
                path: target,
            })
        })
        .collect())
}

/// How a folder is sorted until the user changes it. Like in Explorer, Downloads and everything
/// inside it starts with the newest, and all other folders are sorted by name.
pub fn default_sort(folder: &Path, downloads: Option<&Path>) -> SortConfig {
    let lower = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    if downloads.is_some_and(|downloads| lower(folder).starts_with(lower(downloads))) {
        SortConfig {
            column: SortColumn::DateCreated,
            ascending: false,
        }
    } else {
        SortConfig::default()
    }
}

pub fn sort_entries(entries: &mut [FileEntry], sort: SortConfig) {
    let by_name = |a: &FileEntry, b: &FileEntry| format::compare_names(&a.name_wide, &b.name_wide);
    entries.sort_by(|a, b| {
        let order = match sort.column {
            SortColumn::Name => by_name(a, b),
            SortColumn::DateModified => a.modified.cmp(&b.modified),
            SortColumn::DateCreated => a.created.cmp(&b.created),
            SortColumn::Type => a.file_type.cmp(&b.file_type),
            SortColumn::Size => a.size.cmp(&b.size),
            SortColumn::OriginalLocation => {
                let folder = |e: &FileEntry| e.recycled.as_ref().map(|r| r.folder.to_lowercase());
                folder(a).cmp(&folder(b))
            }
            SortColumn::DateDeleted => {
                let deleted = |e: &FileEntry| e.recycled.as_ref().and_then(|r| r.deleted);
                deleted(a).cmp(&deleted(b))
            }
        };
        let order = if sort.ascending {
            order
        } else {
            order.reverse()
        };
        let folders_first = b.is_dir.cmp(&a.is_dir);
        let folders = match sort.column {
            // The newest item comes first, whatever it is.
            SortColumn::DateModified | SortColumn::DateCreated | SortColumn::DateDeleted => {
                Ordering::Equal
            }
            SortColumn::Type => folders_first,
            // Explorer does not separate deleted folders from deleted files.
            _ if a.recycled.is_some() => Ordering::Equal,
            _ if sort.ascending => folders_first,
            _ => folders_first.reverse(),
        };
        let ties = || match sort.column {
            SortColumn::Name => Ordering::Equal,
            _ => by_name(a, b),
        };
        folders.then(order).then_with(ties)
    });
}
