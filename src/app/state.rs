use crate::background::messages::TabId;
use crate::filesystem::directory::sort_entries;
use crate::filesystem::metadata::{FileEntry, SortConfig, ViewMode};
use crate::filesystem::navigation::{address_text, folder_display_name, parent_directory};
use crate::filesystem::places;
use crate::windows::file_operations::RecycledItem;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct RenameState {
    pub path: PathBuf,
    pub text: String,
    /// The first frame: focus the editor and select the name without its extension.
    pub start: bool,
    pub stem_len: usize,
    /// The extension, if it is hidden while editing.
    pub hidden_suffix: String,
}

/// A place in the history, and how the folder looked when it was left.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub path: PathBuf,
    pub scroll: egui::Vec2,
    pub focus: Option<PathBuf>,
}

/// What happens to the list when results arrive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadKind {
    /// Another folder: start empty and fill up.
    Fresh,
    /// The same folder again: keep showing the old list until the new one is complete.
    Reload,
}

#[derive(Debug, Default)]
pub struct AddressEditor {
    pub text: String,
    pub start: bool,
    pub error: Option<String>,
    pub suggestions: Vec<PathBuf>,
    /// The text the suggestions belong to.
    pub suggested_for: String,
    pub highlighted: Option<usize>,
}

#[derive(Debug)]
pub struct TabState {
    pub id: TabId,
    pub path: PathBuf,
    pub back: Vec<HistoryEntry>,
    pub forward: Vec<HistoryEntry>,

    pub entries: Vec<FileEntry>,
    pub selected: HashSet<PathBuf>,
    /// Where a Shift selection starts.
    pub anchor: Option<PathBuf>,
    /// The item with the keyboard focus.
    pub focus: Option<PathBuf>,
    pub selected_count: usize,
    pub selected_folders: usize,
    pub selected_bytes: u64,

    pub sort: SortConfig,
    pub view_mode: ViewMode,
    pub scroll: egui::Vec2,
    /// Scroll here in the next frame.
    pub scroll_target: Option<egui::Vec2>,
    pub scroll_to_focus: bool,

    pub search_text: String,
    /// The query whose results are shown, if any.
    pub search_query: Option<String>,
    pub search_changed: Option<Instant>,
    pub search_focus: bool,

    pub generation: u64,
    pub load_kind: LoadKind,
    pub loading: bool,
    pub loading_since: Instant,
    incoming: Vec<FileEntry>,
    pub cancel: Arc<AtomicBool>,
    pub error: Option<String>,

    pub rename: Option<RenameState>,
    pub address: Option<AddressEditor>,
    /// Select these once the folder was reloaded.
    pub pending_select: Vec<PathBuf>,
    pub pending_rename: bool,
}

impl TabState {
    pub fn new(id: TabId, path: PathBuf, sort: SortConfig, view_mode: ViewMode) -> Self {
        Self {
            id,
            path,
            back: Vec::new(),
            forward: Vec::new(),
            entries: Vec::new(),
            selected: HashSet::new(),
            anchor: None,
            focus: None,
            selected_count: 0,
            selected_folders: 0,
            selected_bytes: 0,
            sort,
            view_mode,
            scroll: egui::Vec2::ZERO,
            scroll_target: None,
            scroll_to_focus: false,
            search_text: String::new(),
            search_query: None,
            search_changed: None,
            search_focus: false,
            generation: 0,
            load_kind: LoadKind::Fresh,
            loading: false,
            loading_since: Instant::now(),
            incoming: Vec::new(),
            cancel: Arc::default(),
            error: None,
            rename: None,
            address: None,
            pending_select: Vec::new(),
            pending_rename: false,
        }
    }

    pub fn title(&self) -> String {
        match &self.search_query {
            Some(query) => format!("{query} - Search Results in {}", self.folder_name()),
            None => self.folder_name(),
        }
    }

    pub fn is_recycle_bin(&self) -> bool {
        places::is_recycle_bin(&self.path)
    }

    pub fn folder_name(&self) -> String {
        folder_display_name(&self.path)
    }

    // ---- Loading -------------------------------------------------------------------------

    /// Stop whatever is loading and get ready for new results. Returns what identifies them.
    pub fn begin_loading(&mut self, kind: LoadKind) -> (u64, Arc<AtomicBool>) {
        self.stop_loading();
        self.generation += 1;
        self.cancel = Arc::default();
        self.load_kind = kind;
        self.loading = true;
        self.loading_since = Instant::now();
        if kind == LoadKind::Fresh {
            self.entries.clear();
            self.clear_selection();
            self.focus = None;
            self.error = None;
            self.rename = None;
        }
        (self.generation, self.cancel.clone())
    }

    pub fn stop_loading(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.incoming.clear();
        self.loading = false;
    }

    pub fn add_entries(&mut self, mut entries: Vec<FileEntry>) {
        if self.load_kind == LoadKind::Reload {
            self.incoming.append(&mut entries);
        } else if self.entries.is_empty() {
            self.entries = entries;
            self.sort_entries();
        } else if !entries.is_empty() {
            self.entries.append(&mut entries);
            self.sort_entries();
        }
    }

    /// Returns whether renaming the new item should start.
    #[must_use]
    pub fn finish_loading(&mut self) -> bool {
        self.loading = false;
        self.error = None;
        if self.load_kind == LoadKind::Reload {
            self.entries = std::mem::take(&mut self.incoming);
            self.sort_entries();
            let exists: HashSet<&Path> = self.entries.iter().map(|e| e.path.as_path()).collect();
            self.selected.retain(|p| exists.contains(p.as_path()));
            if self
                .rename
                .as_ref()
                .is_some_and(|r| !exists.contains(r.path.as_path()))
            {
                self.rename = None;
            }
        }
        let wanted = std::mem::take(&mut self.pending_select);
        if !wanted.is_empty() {
            self.select_paths(&wanted);
        }
        self.update_selection_stats();
        std::mem::take(&mut self.pending_rename)
    }

    pub fn sort_entries(&mut self) {
        sort_entries(&mut self.entries, self.sort);
    }

    // ---- Selection -----------------------------------------------------------------------

    pub fn index_of(&self, path: Option<&PathBuf>) -> Option<usize> {
        let path = path?;
        self.entries.iter().position(|e| &e.path == path)
    }

    pub fn focus_index(&self) -> Option<usize> {
        self.index_of(self.focus.as_ref())
    }

    fn update_selection_stats(&mut self) {
        self.selected_count = 0;
        self.selected_folders = 0;
        self.selected_bytes = 0;
        if self.selected.is_empty() {
            return;
        }
        for entry in &self.entries {
            if self.selected.contains(&entry.path) {
                self.selected_count += 1;
                self.selected_folders += usize::from(entry.is_dir);
                self.selected_bytes += entry.size;
            }
        }
    }

    fn set_focus(&mut self, index: usize) {
        self.focus = self.entries.get(index).map(|e| e.path.clone());
    }

    pub fn select_single(&mut self, index: usize) {
        self.selected.clear();
        self.set_focus(index);
        self.anchor = self.focus.clone();
        self.selected.extend(self.focus.clone());
        self.update_selection_stats();
    }

    pub fn toggle_select(&mut self, index: usize) {
        self.set_focus(index);
        self.anchor = self.focus.clone();
        if let Some(path) = self.focus.clone()
            && !self.selected.remove(&path)
        {
            self.selected.insert(path);
        }
        self.update_selection_stats();
    }

    /// Select everything between the anchor and `index`. `additive` keeps what is selected.
    pub fn select_range(&mut self, index: usize, additive: bool) {
        let anchor = self.index_of(self.anchor.as_ref()).unwrap_or(index);
        if self.anchor.is_none() {
            self.anchor = self.entries.get(anchor).map(|e| e.path.clone());
        }
        if !additive {
            self.selected.clear();
        }
        let range = anchor.min(index)..=anchor.max(index);
        for entry in self.entries.get(range).unwrap_or_default() {
            self.selected.insert(entry.path.clone());
        }
        self.set_focus(index);
        self.update_selection_stats();
    }

    /// Move the keyboard focus without changing the selection (Ctrl+arrow).
    pub fn move_focus(&mut self, index: usize) {
        self.set_focus(index);
    }

    pub fn set_selection(&mut self, paths: HashSet<PathBuf>) {
        if self.selected != paths {
            self.selected = paths;
            self.update_selection_stats();
        }
    }

    pub fn select_all(&mut self) {
        self.selected = self.entries.iter().map(|e| e.path.clone()).collect();
        self.update_selection_stats();
    }

    pub fn invert_selection(&mut self) {
        self.selected = self
            .entries
            .iter()
            .filter(|e| !self.selected.contains(&e.path))
            .map(|e| e.path.clone())
            .collect();
        self.update_selection_stats();
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.update_selection_stats();
    }

    /// Select items that are in the list, and scroll to them.
    pub fn select_paths(&mut self, paths: &[PathBuf]) {
        let found: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| paths.contains(&e.path))
            .map(|e| e.path.clone())
            .collect();
        if let Some(first) = found.first() {
            self.focus = Some(first.clone());
            self.anchor = self.focus.clone();
            self.scroll_to_focus = true;
            self.selected = found.into_iter().collect();
            self.update_selection_stats();
        }
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selected_entries().map(|e| e.path.clone()).collect()
    }

    pub fn selected_entries(&self) -> impl Iterator<Item = &FileEntry> {
        self.entries
            .iter()
            .filter(|e| self.selected.contains(&e.path))
    }

    /// What to restore from the Recycle Bin: the selection, or everything if nothing is selected.
    pub fn items_to_restore(&self) -> Vec<RecycledItem> {
        let wanted = |e: &&FileEntry| self.selected_count == 0 || self.selected.contains(&e.path);
        self.entries
            .iter()
            .filter(wanted)
            .filter_map(|e| {
                Some(RecycledItem {
                    original: e.recycled.as_ref()?.original.clone(),
                    stored: e.path.clone(),
                })
            })
            .collect()
    }

    /// The entry that rename, properties and the details pane refer to.
    pub fn primary_entry(&self) -> Option<&FileEntry> {
        self.focus_index()
            .map(|i| &self.entries[i])
            .filter(|e| self.selected.contains(&e.path))
            .or_else(|| self.selected_entries().next())
    }

    pub fn start_rename(&mut self, show_extensions: bool) {
        let Some(entry) = self.primary_entry() else {
            return;
        };
        if entry.recycled.is_some() {
            return;
        }
        let shown = entry.display_name(show_extensions);
        self.rename = Some(RenameState {
            path: entry.path.clone(),
            text: shown.to_owned(),
            start: true,
            stem_len: entry.stem().chars().count(),
            hidden_suffix: entry.name[shown.len()..].to_owned(),
        });
        self.focus = self.rename.as_ref().map(|r| r.path.clone());
        self.scroll_to_focus = true;
    }

    // ---- Navigation ----------------------------------------------------------------------

    fn current_place(&self) -> HistoryEntry {
        HistoryEntry {
            path: self.path.clone(),
            scroll: self.scroll,
            focus: self.focus.clone(),
        }
    }

    /// Change the location without loading anything yet.
    fn arrive(&mut self, path: PathBuf) {
        self.path = path;
        self.search_text.clear();
        self.search_query = None;
        self.search_changed = None;
        self.address = None;
        self.pending_select.clear();
        self.pending_rename = false;
        self.scroll = egui::Vec2::ZERO;
        self.scroll_target = Some(egui::Vec2::ZERO);
    }

    pub fn go_to(&mut self, path: PathBuf) {
        if self.path != path {
            // Going up selects the folder we came out of.
            let came_from =
                (parent_directory(&self.path).as_ref() == Some(&path)).then(|| self.path.clone());
            let place = self.current_place();
            self.back.push(place);
            self.forward.clear();
            self.arrive(path);
            self.pending_select.extend(came_from);
        } else {
            self.arrive(path);
        }
    }

    fn return_to(&mut self, place: HistoryEntry) {
        self.arrive(place.path);
        self.scroll_target = Some(place.scroll);
        self.pending_select.extend(place.focus);
    }

    /// Go back by `steps`. Returns false if there is nowhere to go.
    pub fn go_back(&mut self, steps: usize) -> bool {
        let mut here = self.current_place();
        for _ in 0..steps {
            let Some(place) = self.back.pop() else {
                return false;
            };
            self.forward.push(std::mem::replace(&mut here, place));
        }
        self.return_to(here);
        steps > 0
    }

    pub fn go_forward(&mut self, steps: usize) -> bool {
        let mut here = self.current_place();
        for _ in 0..steps {
            let Some(place) = self.forward.pop() else {
                return false;
            };
            self.back.push(std::mem::replace(&mut here, place));
        }
        self.return_to(here);
        steps > 0
    }

    pub fn start_address_edit(&mut self) {
        self.address = Some(AddressEditor {
            text: address_text(&self.path),
            start: true,
            ..Default::default()
        });
    }
}
