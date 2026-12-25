use crate::background::messages::TabId;
use crate::config::settings::SidePaneMode;
use crate::filesystem::metadata::{SortColumn, ViewMode};
use crate::theme::ThemeMode;
use crate::windows::dwm::BackdropMode;
use crate::windows::file_operations::RecycledItem;
use crate::windows::shell::NewItemType;
use std::path::PathBuf;

/// Everything the interface can ask the app to do.
#[derive(Debug, Clone)]
pub enum AppAction {
    // Tabs and windows
    NewTab,
    OpenInNewTab(PathBuf),
    DuplicateTab(TabId),
    CloseTab(TabId),
    CloseActiveTab,
    ReopenTab,
    CloseOtherTabs(TabId),
    CloseTabsToTheRight(TabId),
    SelectTab(TabId),
    /// Move by this many tabs, wrapping around.
    CycleTab(isize),
    SelectTabAt(usize),
    ReorderTab {
        from: usize,
        to: usize,
    },
    NewWindow(PathBuf),
    NewWindowHere,
    ToggleFullscreen,

    // Navigation
    Navigate(PathBuf),
    GoBack(usize),
    GoForward(usize),
    GoUp,
    Refresh,
    /// Open folders in Mica and files with their program.
    Open(Vec<PathBuf>),
    SubmitAddress(String),
    FocusAddressBar,
    FocusSearch,
    SetSearch(String),

    // View
    SortBy(SortColumn),
    SetSortAscending(bool),
    SetViewMode(ViewMode),
    ZoomView(i32),
    ToggleColumn(SortColumn),
    ToggleHidden,
    ToggleExtensions,
    ToggleCompact,
    SetThemeMode(ThemeMode),
    SetBackdropMode(BackdropMode),
    ToggleSidePane(SidePaneMode),

    // Files
    NewFolder,
    NewFile(NewItemType),
    NewShortcut,
    Copy,
    Cut,
    Paste,
    PasteShortcut,
    PasteInto(PathBuf),
    StartRename,
    CommitRename(String),
    CancelRename,
    Delete {
        permanent: bool,
    },
    /// Put these items from the Recycle Bin back where they came from.
    Restore(Vec<RecycledItem>),
    EmptyRecycleBin,
    Undo,
    Redo,
    SelectAll,
    SelectNone,
    InvertSelection,
    CopyPath(Vec<PathBuf>),
    CopySelectedPaths,
    OpenInTerminal(PathBuf),
    OpenInExplorer(PathBuf),
    OpenWith {
        path: PathBuf,
        app_id: String,
    },
    ChooseApp(PathBuf),
    Share,
    ShowProperties(Vec<PathBuf>),
    ShowSelectedProperties,
    Pin(PathBuf),
    Unpin(PathBuf),
    StartDrag(Vec<PathBuf>),

    // Menus
    OpenContextMenu {
        pos: egui::Pos2,
        target: MenuTarget,
    },
    ShowNativeMenu {
        folder: PathBuf,
        paths: Vec<PathBuf>,
        pos: egui::Pos2,
    },
    ShowNativeMenuAtFocus,
}

/// What a context menu was opened on.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuTarget {
    /// The selected items of the current folder.
    Selection,
    /// The empty space of the current folder.
    Background,
    /// A folder or file shown outside of a file list, such as in the navigation pane.
    Place {
        path: PathBuf,
        is_dir: bool,
        pinned: bool,
    },
    Tab(TabId),
}
