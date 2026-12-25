use super::{drives, places};
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct BreadcrumbSegment {
    pub label: String,
    pub path: PathBuf,
}

/// The way from This PC down to `path`.
pub fn build_breadcrumbs(path: &Path) -> Vec<BreadcrumbSegment> {
    if let Some(name) = places::virtual_name(path) {
        return vec![BreadcrumbSegment {
            label: name.to_owned(),
            path: path.to_path_buf(),
        }];
    }

    let mut segments = Vec::new();
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component);
        match component {
            Component::Prefix(_) => {}
            Component::RootDir | Component::Normal(_) => segments.push(BreadcrumbSegment {
                label: folder_display_name(&current),
                path: current.clone(),
            }),
            Component::CurDir | Component::ParentDir => {}
        }
    }
    let top = if path.to_string_lossy().starts_with(r"\\") {
        places::network()
    } else {
        places::this_pc()
    };
    segments.insert(
        0,
        BreadcrumbSegment {
            label: folder_display_name(&top),
            path: top,
        },
    );
    segments
}

/// Folder names inside `path` as they appear in the address bar's drop-down.
pub fn list_subdirectories(path: &Path, show_hidden: bool) -> Vec<PathBuf> {
    if places::is_this_pc(path) {
        return drives::list_drives().into_iter().map(|d| d.path).collect();
    }
    if places::is_recycle_bin(path) {
        return Vec::new();
    }
    let mut entries = super::directory::read_directory(path, show_hidden).unwrap_or_default();
    entries.retain(|e| e.is_dir);
    super::directory::sort_entries(&mut entries, Default::default());
    entries.into_iter().map(|e| e.path).collect()
}

/// Folders that complete what was typed so far.
pub fn autocomplete_path(input: &str) -> Vec<PathBuf> {
    let typed = crate::windows::shell::expand_environment(input.trim().trim_matches('"'));
    let Some(split) = typed.rfind(['\\', '/']) else {
        return Vec::new();
    };
    let (dir, prefix) = typed.split_at(split + 1);
    let prefix = prefix.to_lowercase();
    let mut matches: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|item| {
            item.file_name()
                .to_string_lossy()
                .to_lowercase()
                .starts_with(&prefix)
        })
        .map(|item| item.path())
        .filter(|path| path.is_dir())
        .take(200)
        .collect();
    matches.sort_by_key(|p| p.as_os_str().to_string_lossy().to_lowercase());
    matches.truncate(12);
    matches
}

pub fn folder_display_name(path: &Path) -> String {
    if let Some(name) = places::virtual_name(path) {
        return name.to_owned();
    }
    if let Some(name) = path.file_name() {
        return name.to_string_lossy().into_owned();
    }
    if let Some(name) = drives::known_display_name(path) {
        return name;
    }
    let text = path.to_string_lossy();
    let trimmed = text.trim_end_matches('\\');
    if trimmed.is_empty() {
        text.into_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The text shown when the address bar is being edited.
pub fn address_text(path: &Path) -> String {
    folder_display_name_if_virtual(path).unwrap_or_else(|| path.display().to_string())
}

fn folder_display_name_if_virtual(path: &Path) -> Option<String> {
    places::virtual_name(path).map(str::to_owned)
}

pub fn parent_directory(path: &Path) -> Option<PathBuf> {
    if places::is_virtual(path) {
        return None;
    }
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Some(parent.to_path_buf()),
        _ if path.to_string_lossy().starts_with(r"\\") => Some(places::network()),
        _ => Some(places::this_pc()),
    }
}

/// The closest folder that still exists, for when the current one was deleted.
pub fn nearest_existing(path: &Path) -> PathBuf {
    path.ancestors()
        .skip(1)
        .find(|p| !p.as_os_str().is_empty() && p.is_dir())
        .map_or_else(places::this_pc, Path::to_path_buf)
}
