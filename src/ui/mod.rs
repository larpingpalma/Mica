pub mod address_bar;
pub mod app_icon;
pub mod command_bar;
pub mod context_menu;
pub mod details_view;
pub mod dialogs;
pub mod file_view;
pub mod grid_view;
pub mod home_view;
pub mod icons;
pub mod menu;
pub mod navigation;
pub mod rename;
pub mod side_pane;
pub mod sidebar;
pub mod status_bar;
pub mod this_pc_view;
pub mod titlebar;
pub mod widgets;

use crate::app::events::AppAction;
use crate::background::images::ImageCache;
use crate::background::messages::Places;
use crate::background::messages::TabId;
use crate::background::workers::BackgroundWorkers;
use crate::config::AppSettings;
use crate::filesystem::places;
use crate::theme::ThemeColors;
use crate::windows::drag_drop::{DragHover, DropZones};
use crate::windows::shell::OpenWithApp;
use crate::windows::shell_image::{self, ImageSource};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Things the interface remembers between frames that belong to no tab.
#[derive(Default)]
pub struct UiState {
    /// Folders inside other folders, for the navigation pane and the address bar.
    pub subfolders: HashMap<PathBuf, Vec<PathBuf>>,
    subfolders_requested: HashSet<PathBuf>,
    /// Expanded rows of the navigation pane.
    pub expanded: HashSet<PathBuf>,
    pub open_with: HashMap<String, Vec<OpenWithApp>>,
    open_with_requested: HashSet<String>,
    /// The file shown in the preview pane, and its text once loaded.
    pub preview: Option<(PathBuf, u64)>,
    pub preview_text: Option<String>,
    pub preview_loaded: bool,
    /// The tab that dragged files hover over, and since when.
    pub tab_hover: Option<(TabId, Instant)>,
    /// Where the focused item is on screen.
    pub focus_rect: Option<egui::Rect>,
    pub context_menu: Option<context_menu::ContextMenu>,
    pub marquee: Option<file_view::Marquee>,
    /// What the main area shows, and since when.
    pub shown: Option<(file_view::Shown, Option<f64>)>,
    /// A click on the name of a selected item starts renaming, unless a second click follows.
    pub rename_click: Option<(PathBuf, Instant)>,
    /// The mouse went down on an item that was the only one selected.
    pub pressed_alone: bool,
    /// This press already started a drag.
    pub drag_handled: bool,
    /// When a character was typed that names cannot contain.
    pub name_hint: Option<Instant>,
    pub typed: String,
    pub typed_at: Option<Instant>,
    pub suggestions_rect: Option<egui::Rect>,
    pub quick_access_collapsed: bool,
    pub recent_collapsed: bool,
    pub drives_collapsed: bool,
}

impl UiState {
    /// Make the next use load the folders again.
    pub fn forget_subfolders(&mut self) {
        self.subfolders_requested.clear();
    }
}

/// What every part of the window needs to draw itself.
pub struct Cx<'a> {
    pub state: &'a mut UiState,
    pub colors: ThemeColors,
    pub settings: &'a mut AppSettings,
    pub places: &'a Places,
    pub images: &'a mut ImageCache,
    pub workers: &'a BackgroundWorkers,
    pub actions: &'a mut Vec<AppAction>,
    /// Where files can be dropped in this frame.
    pub drops: &'a mut DropZones,
    pub drag: Option<DragHover>,
    /// Items that were cut and wait to be pasted.
    pub cut: &'a HashSet<PathBuf>,
    pub clipboard_has_files: bool,
    /// Whether keys go to the file list, and not to a text field, menu or dialog.
    pub keys: bool,
    /// Outline the focused item, because the keyboard was used last.
    pub show_focus: bool,
}

impl Cx<'_> {
    pub fn act(&mut self, action: AppAction) {
        self.actions.push(action);
    }

    /// Whether dragged files would land in this folder.
    pub fn is_drop_target(&self, path: &Path) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|d| d.target.as_deref() == Some(path))
    }

    /// The icon of a folder, drive or virtual place.
    pub fn place_image(&self, path: &Path) -> ImageSource {
        if places::is_home(path) {
            shell_image::HOME
        } else if places::is_this_pc(path) {
            shell_image::THIS_PC
        } else if places::is_network(path) {
            shell_image::NETWORK
        } else if places::is_recycle_bin(path) {
            ImageSource::RecycleBin(self.places.bin_has_items)
        } else if let Some(cloud) = self.places.clouds.iter().find(|c| c.path == path) {
            cloud.icon.clone()
        } else {
            ImageSource::Item(path.to_path_buf(), 0)
        }
    }

    pub fn paint_place(&mut self, painter: &egui::Painter, rect: egui::Rect, path: &Path) {
        let source = self.place_image(path);
        self.images.paint_source(painter, rect, &source);
    }

    /// The folders inside `parent`. Loads them the first time, and then returns `None`.
    pub fn subfolders(&mut self, parent: &Path) -> Option<Vec<PathBuf>> {
        if self.state.subfolders_requested.insert(parent.to_path_buf()) {
            self.workers
                .list_subfolders(parent.to_path_buf(), self.settings.show_hidden);
        }
        self.state.subfolders.get(parent).cloned()
    }

    /// Programs that can open this type of file, once they are known.
    pub fn open_with_apps(&mut self, extension: &str) -> Vec<OpenWithApp> {
        if self.state.open_with_requested.insert(extension.to_owned()) {
            self.workers.find_open_with_apps(extension.to_owned());
        }
        self.state
            .open_with
            .get(extension)
            .cloned()
            .unwrap_or_default()
    }
}
