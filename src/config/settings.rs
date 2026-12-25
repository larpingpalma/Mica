use crate::filesystem::directory::default_sort;
use crate::filesystem::metadata::{SortColumn, SortConfig, ViewMode};
use crate::theme::ThemeMode;
use crate::theme::metrics::{DEFAULT_PREVIEW_WIDTH, DEFAULT_SIDEBAR_WIDTH};
use crate::windows::com::same_path;
use crate::windows::dwm::BackdropMode;
use crate::windows::shell;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How many folders keep a sort order of their own.
const MAX_FOLDER_SORTS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SidePaneMode {
    #[default]
    None,
    Details,
    Preview,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnWidths {
    pub name: f32,
    pub date_modified: f32,
    pub file_type: f32,
    pub size: f32,
    pub date_created: f32,
    pub original_location: f32,
    pub date_deleted: f32,
}

impl Default for ColumnWidths {
    fn default() -> Self {
        Self {
            name: 257.0,
            date_modified: 144.0,
            file_type: 120.0,
            size: 80.0,
            date_created: 144.0,
            original_location: 260.0,
            date_deleted: 144.0,
        }
    }
}

impl ColumnWidths {
    pub fn get(&self, column: SortColumn) -> f32 {
        match column {
            SortColumn::Name => self.name,
            SortColumn::DateModified => self.date_modified,
            SortColumn::Type => self.file_type,
            SortColumn::Size => self.size,
            SortColumn::DateCreated => self.date_created,
            SortColumn::OriginalLocation => self.original_location,
            SortColumn::DateDeleted => self.date_deleted,
        }
    }

    pub fn set(&mut self, column: SortColumn, width: f32) {
        let width = width.clamp(40.0, 1600.0);
        match column {
            SortColumn::Name => self.name = width,
            SortColumn::DateModified => self.date_modified = width,
            SortColumn::Type => self.file_type = width,
            SortColumn::Size => self.size = width,
            SortColumn::DateCreated => self.date_created = width,
            SortColumn::OriginalLocation => self.original_location = width,
            SortColumn::DateDeleted => self.date_deleted = width,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColumnVisibility {
    pub date_modified: bool,
    pub file_type: bool,
    pub size: bool,
    pub date_created: bool,
}

impl Default for ColumnVisibility {
    fn default() -> Self {
        Self {
            date_modified: true,
            file_type: true,
            size: true,
            date_created: false,
        }
    }
}

impl ColumnVisibility {
    pub fn is_visible(&self, column: SortColumn) -> bool {
        match column {
            SortColumn::Name | SortColumn::OriginalLocation | SortColumn::DateDeleted => true,
            SortColumn::DateModified => self.date_modified,
            SortColumn::Type => self.file_type,
            SortColumn::Size => self.size,
            SortColumn::DateCreated => self.date_created,
        }
    }

    pub fn toggle(&mut self, column: SortColumn) {
        match column {
            SortColumn::Name | SortColumn::OriginalLocation | SortColumn::DateDeleted => {}
            SortColumn::DateModified => self.date_modified = !self.date_modified,
            SortColumn::Type => self.file_type = !self.file_type,
            SortColumn::Size => self.size = !self.size,
            SortColumn::DateCreated => self.date_created = !self.date_created,
        }
    }
}

/// A folder that is not sorted the way it would be by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FolderSort {
    pub folder: String,
    pub sort: SortConfig,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub window_maximized: bool,
    pub theme_mode: ThemeMode,
    pub backdrop_mode: BackdropMode,
    pub sidebar_width: f32,
    pub preview_width: f32,
    pub side_pane_mode: SidePaneMode,
    pub default_view_mode: ViewMode,
    /// The most recently changed folder is last.
    pub folder_sorts: Vec<FolderSort>,
    pub show_hidden: bool,
    pub show_extensions: bool,
    pub compact_view: bool,
    pub column_widths: ColumnWidths,
    pub column_visibility: ColumnVisibility,
    /// Folders pinned by earlier versions of Mica. New pins go to Windows' own Quick access.
    pub pinned_folders: Vec<PathBuf>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window_width: 1180.0,
            window_height: 720.0,
            window_x: None,
            window_y: None,
            window_maximized: false,
            theme_mode: ThemeMode::Auto,
            backdrop_mode: BackdropMode::Acrylic,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            preview_width: DEFAULT_PREVIEW_WIDTH,
            side_pane_mode: SidePaneMode::None,
            default_view_mode: ViewMode::Details,
            folder_sorts: Vec::new(),
            show_hidden: false,
            show_extensions: true,
            compact_view: false,
            column_widths: ColumnWidths::default(),
            column_visibility: ColumnVisibility::default(),
            pinned_folders: Vec::new(),
        }
    }
}

impl AppSettings {
    /// How to sort a folder: the way the user left it, or else like Explorer does.
    pub fn sort_in(&self, folder: &Path) -> SortConfig {
        self.folder_sorts
            .iter()
            .find(|s| same_path(Path::new(&s.folder), folder))
            .map_or_else(
                || default_sort(folder, shell::downloads().as_deref()),
                |s| s.sort,
            )
    }

    pub fn remember_sort(&mut self, folder: &Path, sort: SortConfig) {
        self.folder_sorts
            .retain(|s| !same_path(Path::new(&s.folder), folder));
        if sort == self.sort_in(folder) {
            return;
        }
        // A name that is not valid Unicode cannot be written to the settings file.
        if let Some(folder) = folder.to_str() {
            self.folder_sorts.push(FolderSort {
                folder: folder.to_owned(),
                sort,
            });
        }
        if self.folder_sorts.len() > MAX_FOLDER_SORTS {
            self.folder_sorts.remove(0);
        }
    }
}
