use crate::error::MicaError;
use crate::filesystem::drives::DriveInfo;
use crate::filesystem::metadata::FileEntry;
use crate::windows::file_operations::{Outcome, RecycledItem, UndoAction};
use crate::windows::quick_access::{CloudFolder, QuickItem};
use crate::windows::shell::{KnownFolder, NewItemType, OpenWithApp};
use std::path::PathBuf;

pub type TabId = u64;

#[derive(Debug, Clone)]
pub enum FileOpRequest {
    Copy {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
    },
    Move {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        /// Set when pasting cut files: empty this version of the clipboard afterwards.
        clear_clipboard: Option<u32>,
    },
    Shortcuts {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
    },
    Rename(Vec<(PathBuf, String)>),
    Delete {
        paths: Vec<PathBuf>,
        permanent: bool,
    },
    Restore(Vec<RecycledItem>),
    EmptyRecycleBin,
    CreateFolder {
        dir: PathBuf,
    },
    CreateFile {
        dir: PathBuf,
        kind: NewItemType,
    },
    Undo(UndoAction),
    Redo(UndoAction),
}

/// Where a finished operation goes in the undo history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum History {
    /// A new action. Clears the redo list.
    New,
    Undone,
    Redone,
}

/// Everything in the navigation pane, Home and This PC.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Places {
    pub drives: Vec<DriveInfo>,
    pub known: Vec<KnownFolder>,
    pub quick: Vec<QuickItem>,
    pub clouds: Vec<CloudFolder>,
    pub new_types: Vec<NewItemType>,
    pub bin_has_items: bool,
}

#[derive(Debug)]
pub enum AddressTarget {
    Folder(PathBuf),
    File(PathBuf),
    /// A program was started.
    Launched,
}

#[derive(Debug)]
pub enum BgEvent {
    /// Part of a folder or search. `generation` tells outdated results apart.
    Entries {
        tab_id: TabId,
        generation: u64,
        entries: Vec<FileEntry>,
    },
    Completed {
        tab_id: TabId,
        generation: u64,
    },
    Failed {
        tab_id: TabId,
        generation: u64,
        error: MicaError,
    },
    Places(Places),
    AddressResolved {
        tab_id: TabId,
        result: Result<AddressTarget, String>,
    },
    Suggestions {
        input: String,
        folders: Vec<PathBuf>,
    },
    Subfolders {
        parent: PathBuf,
        folders: Vec<PathBuf>,
    },
    OpenWithApps {
        extension: String,
        apps: Vec<OpenWithApp>,
    },
    TextPreview {
        path: PathBuf,
        text: Option<String>,
    },
    FileOpDone {
        tab_id: TabId,
        history: History,
        start_rename: bool,
        outcome: Outcome,
    },
    FileOpFailed {
        error: MicaError,
    },
    /// A shell action such as "Properties" did not work.
    ShellFailed {
        error: MicaError,
    },
    /// A command from the native menu that Mica handles itself.
    MenuVerb {
        verb: String,
        paths: Vec<PathBuf>,
    },
}
