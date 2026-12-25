use crate::filesystem::places;
use crate::windows::com::wide;
use crate::windows::format;
use crate::windows::recycle_bin::Recycled;
use crate::windows::shell_image::ImageSource;
use serde::{Deserialize, Serialize};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortColumn {
    #[default]
    Name,
    DateModified,
    Type,
    Size,
    DateCreated,
    // Only in the Recycle Bin.
    OriginalLocation,
    DateDeleted,
}

impl SortColumn {
    pub const ALL: [Self; 5] = [
        Self::Name,
        Self::DateModified,
        Self::Type,
        Self::Size,
        Self::DateCreated,
    ];

    pub const RECYCLE_BIN: [Self; 7] = [
        Self::Name,
        Self::OriginalLocation,
        Self::DateDeleted,
        Self::Size,
        Self::Type,
        Self::DateModified,
        Self::DateCreated,
    ];

    /// The columns that exist in a folder.
    pub fn all_in(folder: &Path) -> &'static [Self] {
        if places::is_recycle_bin(folder) {
            &Self::RECYCLE_BIN
        } else {
            &Self::ALL
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::DateModified => "Date modified",
            Self::Type => "Type",
            Self::Size => "Size",
            Self::DateCreated => "Date created",
            Self::OriginalLocation => "Original location",
            Self::DateDeleted => "Date deleted",
        }
    }

    /// Explorer starts with the newest and the largest.
    pub fn ascending_by_default(self) -> bool {
        matches!(self, Self::Name | Self::Type | Self::OriginalLocation)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortConfig {
    pub column: SortColumn,
    pub ascending: bool,
}

impl Default for SortConfig {
    fn default() -> Self {
        Self {
            column: SortColumn::Name,
            ascending: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ViewMode {
    ExtraLargeIcons,
    LargeIcons,
    MediumIcons,
    SmallIcons,
    List,
    #[default]
    Details,
    Tiles,
    Content,
}

impl ViewMode {
    /// In the order of the View menu and of Ctrl+Shift+1 to 8.
    pub const ALL: [Self; 8] = [
        Self::ExtraLargeIcons,
        Self::LargeIcons,
        Self::MediumIcons,
        Self::SmallIcons,
        Self::List,
        Self::Details,
        Self::Tiles,
        Self::Content,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ExtraLargeIcons => "Extra large icons",
            Self::LargeIcons => "Large icons",
            Self::MediumIcons => "Medium icons",
            Self::SmallIcons => "Small icons",
            Self::List => "List",
            Self::Details => "Details",
            Self::Tiles => "Tiles",
            Self::Content => "Content",
        }
    }
}

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;
const READONLY: u32 = 0x1;

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    /// Null-terminated, for Windows' own name comparison.
    pub name_wide: Vec<u16>,
    /// Lower case, without the dot. Empty for folders.
    pub extension: String,
    pub is_dir: bool,
    pub attributes: u32,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub created: Option<SystemTime>,
    pub file_type: Arc<str>,
    pub modified_str: String,
    pub created_str: String,
    pub size_str: String,
    /// Set for items in the Recycle Bin. Their `path` is where they are kept until then.
    pub recycled: Option<Box<Recycled>>,
}

impl FileEntry {
    pub fn is_hidden(&self) -> bool {
        self.attributes & HIDDEN != 0
    }

    /// Operating system files that Explorer hides even when hidden items are shown.
    pub fn is_protected(&self) -> bool {
        self.attributes & (HIDDEN | SYSTEM) == (HIDDEN | SYSTEM)
    }

    pub fn is_shortcut(&self) -> bool {
        matches!(self.extension.as_str(), "lnk" | "url")
    }

    /// The name as shown. Shortcuts never show their extension.
    pub fn display_name(&self, show_extensions: bool) -> &str {
        if self.is_dir || self.extension.is_empty() || (show_extensions && !self.is_shortcut()) {
            &self.name
        } else {
            self.stem()
        }
    }

    pub fn stem(&self) -> &str {
        match self.name.rfind('.') {
            Some(dot) if dot > 0 && !self.is_dir => &self.name[..dot],
            _ => &self.name,
        }
    }

    pub fn is_image(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "jfif"
                | "webp"
                | "gif"
                | "bmp"
                | "ico"
                | "tif"
                | "tiff"
                | "heic"
                | "heif"
                | "avif"
                | "svg"
        )
    }

    /// Changes when the contents change, so stale thumbnails are not reused.
    pub fn stamp(&self) -> u64 {
        self.modified
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis() as u64)
    }

    /// Most icons depend only on the file type, so they can be shared.
    pub fn icon_source(&self) -> ImageSource {
        if self.is_dir {
            // Windows only looks for a custom folder icon if one of these is set.
            if self.attributes & (READONLY | SYSTEM) != 0 {
                ImageSource::Item(self.path.clone(), 0)
            } else {
                ImageSource::Folder
            }
        } else {
            match self.extension.as_str() {
                "exe" | "lnk" | "ico" | "url" | "cur" | "ani" | "scr" | "appref-ms" | "msc"
                | "cpl" => ImageSource::Item(self.path.clone(), self.stamp()),
                ext => ImageSource::Extension(ext.into()),
            }
        }
    }
}

/// `metadata` must describe the item itself, not the target of a link.
pub fn build_file_entry(path: PathBuf, metadata: &std::fs::Metadata) -> FileEntry {
    let file_name = path.file_name().unwrap_or(path.as_os_str());
    let name = file_name.to_string_lossy().into_owned();
    let name_wide = wide(file_name);
    let attributes = metadata.file_attributes();
    // Junctions and folder symlinks count as folders, which `Metadata::is_dir` denies.
    let is_dir = attributes & DIRECTORY != 0;
    let extension = match name.rfind('.') {
        Some(dot) if dot > 0 && !is_dir => name[dot + 1..].to_lowercase(),
        _ => String::new(),
    };
    let size = if is_dir { 0 } else { metadata.len() };
    let modified = metadata.modified().ok();
    let created = metadata.created().ok();
    FileEntry {
        file_type: format::type_name(&extension, is_dir),
        modified_str: format::date_time(modified),
        size_str: if is_dir {
            String::new()
        } else {
            format::byte_size(size)
        },
        created_str: format::date_time(created),
        created,
        path,
        name,
        name_wide,
        extension,
        is_dir,
        attributes,
        size,
        modified,
        recycled: None,
    }
}
