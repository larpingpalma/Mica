use crate::app::events::AppAction;
use crate::app::explorer::{MicaExplorerApp, Question};
use crate::app::state::LoadKind;
use crate::background::messages::{AddressTarget, BgEvent, FileOpRequest};
use crate::config::settings::SidePaneMode;
use crate::error::MicaResult;
use crate::filesystem::metadata::{FileEntry, SortConfig, ViewMode};
use crate::filesystem::navigation::{address_text, parent_directory};
use crate::filesystem::places;
use crate::windows::clipboard::{
    DropEffect, clipboard_sequence, get_clipboard_files, paths_to_clipboard_text,
    set_clipboard_files, set_clipboard_text,
};
use crate::windows::{drag_drop, native_menu, recycle_bin, shell, window};
use egui::{Context, ViewportCommand};
use std::path::{Path, PathBuf};

/// From small to large, for Ctrl and the mouse wheel.
const ZOOM_ORDER: [ViewMode; 8] = [
    ViewMode::Content,
    ViewMode::Tiles,
    ViewMode::Details,
    ViewMode::List,
    ViewMode::SmallIcons,
    ViewMode::MediumIcons,
    ViewMode::LargeIcons,
    ViewMode::ExtraLargeIcons,
];

impl MicaExplorerApp {
    pub(super) fn navigate(&mut self, index: usize, path: PathBuf) {
        self.tabs[index].go_to(path);
        self.load(index, LoadKind::Fresh);
    }

    fn owner(&self) -> isize {
        self.hwnd
    }

    pub(super) fn perform(&mut self, ctx: &Context, action: AppAction) {
        match action {
            // ---- Tabs and windows
            AppAction::NewTab => {
                let index = self.add_tab(places::home());
                self.select_tab(index);
            }
            AppAction::OpenInNewTab(path) => {
                if !recycle_bin::is_stored(&path) {
                    self.add_tab(path);
                }
            }
            AppAction::DuplicateTab(id) => {
                if let Some(index) = self.tab_index(id) {
                    let path = self.tabs[index].path.clone();
                    let new = self.add_tab(path);
                    self.select_tab(new);
                }
            }
            AppAction::ReopenTab => {
                if let Some(path) = self.closed_tabs.pop() {
                    let index = self.add_tab(path);
                    self.select_tab(index);
                }
            }
            AppAction::CloseActiveTab => self.close_tab(ctx, self.active),
            AppAction::CloseTab(id) => {
                if let Some(index) = self.tab_index(id) {
                    self.close_tab(ctx, index);
                }
            }
            AppAction::CloseOtherTabs(id) => self.keep_tabs(id, |i, kept| i == kept),
            AppAction::CloseTabsToTheRight(id) => self.keep_tabs(id, |i, kept| i <= kept),
            AppAction::SelectTab(id) => {
                if let Some(index) = self.tab_index(id) {
                    self.select_tab(index);
                }
            }
            AppAction::CycleTab(step) => {
                let count = self.tabs.len() as isize;
                self.select_tab((self.active as isize + step).rem_euclid(count) as usize);
            }
            // Ctrl+9 is the last tab, however many there are.
            AppAction::SelectTabAt(8) => self.select_tab(self.tabs.len() - 1),
            AppAction::SelectTabAt(index) => self.select_tab(index),
            AppAction::ReorderTab { from, to } => {
                if from < self.tabs.len() && to < self.tabs.len() {
                    let active = self.tabs[self.active].id;
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = self.tab_index(active).unwrap_or(0);
                }
            }
            AppAction::NewWindow(path) => {
                self.workers
                    .shell_action(move || shell::open_new_window(&path));
            }
            AppAction::NewWindowHere => {
                let path = self.tab().path.clone();
                self.perform(ctx, AppAction::NewWindow(path));
            }
            AppAction::ToggleFullscreen => {
                let is_full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!is_full));
            }

            // ---- Navigation
            AppAction::Navigate(path) => self.navigate(self.active, path),
            AppAction::GoBack(steps) => {
                if self.tab().go_back(steps) {
                    self.load(self.active, LoadKind::Fresh);
                }
            }
            AppAction::GoForward(steps) => {
                if self.tab().go_forward(steps) {
                    self.load(self.active, LoadKind::Fresh);
                }
            }
            AppAction::GoUp => {
                if let Some(parent) = parent_directory(&self.tab().path) {
                    self.navigate(self.active, parent);
                }
            }
            AppAction::Refresh => {
                self.ui.forget_subfolders();
                self.workers.refresh_places();
                let kind = if self.tab().error.is_some() {
                    LoadKind::Fresh
                } else {
                    LoadKind::Reload
                };
                self.load(self.active, kind);
            }
            AppAction::Open(paths) => self.open(paths),
            AppAction::SubmitAddress(text) => {
                let (id, path) = (self.tab().id, self.tab().path.clone());
                if text.trim() == address_text(&path) {
                    self.perform(ctx, AppAction::Refresh);
                } else if !text.trim().is_empty() {
                    self.workers.resolve_address(id, text, path);
                }
            }
            AppAction::FocusAddressBar => self.tab().start_address_edit(),
            AppAction::FocusSearch => self.tab().search_focus = true,
            AppAction::SetSearch(text) => self.set_search(&text),

            // ---- View
            AppAction::SortBy(column) => {
                let old = self.tab().sort;
                let ascending = if old.column == column {
                    !old.ascending
                } else {
                    column.ascending_by_default()
                };
                self.set_sort(SortConfig { column, ascending });
            }
            AppAction::SetSortAscending(ascending) => {
                let column = self.tab().sort.column;
                self.set_sort(SortConfig { column, ascending });
            }
            AppAction::SetViewMode(mode) => {
                self.settings.default_view_mode = mode;
                let tab = self.tab();
                tab.view_mode = mode;
                tab.scroll_to_focus = true;
            }
            AppAction::ZoomView(step) => {
                let mode = self.tab().view_mode;
                let index = ZOOM_ORDER.iter().position(|m| *m == mode).unwrap_or(0);
                let last = ZOOM_ORDER.len() as i32 - 1;
                let next = (index as i32 + step).clamp(0, last) as usize;
                self.perform(ctx, AppAction::SetViewMode(ZOOM_ORDER[next]));
            }
            AppAction::ToggleColumn(column) => self.settings.column_visibility.toggle(column),
            AppAction::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                self.ui.forget_subfolders();
                self.reload_active();
            }
            AppAction::ToggleExtensions => {
                self.settings.show_extensions = !self.settings.show_extensions;
            }
            AppAction::ToggleCompact => self.settings.compact_view = !self.settings.compact_view,
            AppAction::SetThemeMode(mode) => {
                self.settings.theme_mode = mode;
                self.apply_colors(ctx);
            }
            AppAction::SetBackdropMode(mode) => {
                self.settings.backdrop_mode = mode;
                self.apply_colors(ctx);
            }
            AppAction::ToggleSidePane(mode) => {
                self.settings.side_pane_mode = if self.settings.side_pane_mode == mode {
                    SidePaneMode::None
                } else {
                    mode
                };
            }

            // ---- Files
            AppAction::NewFolder => {
                if let Some(dir) = self.writable_folder() {
                    self.file_op(FileOpRequest::CreateFolder { dir });
                }
            }
            AppAction::NewFile(kind) => {
                if let Some(dir) = self.writable_folder() {
                    self.file_op(FileOpRequest::CreateFile { dir, kind });
                }
            }
            AppAction::NewShortcut => {
                if let Some(dir) = self.writable_folder() {
                    self.workers.shell_action(move || shell::new_shortcut(&dir));
                }
            }
            AppAction::Copy => self.put_on_clipboard(DropEffect::Copy),
            AppAction::Cut => self.put_on_clipboard(DropEffect::Move),
            AppAction::Paste => {
                if let Some(dir) = self.writable_folder() {
                    self.paste(dir);
                }
            }
            AppAction::PasteInto(dir) => self.paste(dir),
            AppAction::PasteShortcut => {
                if let Some(dest_dir) = self.writable_folder()
                    && let Ok(Some(files)) = get_clipboard_files()
                {
                    self.file_op(FileOpRequest::Shortcuts {
                        sources: files.paths,
                        dest_dir,
                    });
                }
            }
            AppAction::StartRename => {
                let extensions = self.settings.show_extensions;
                self.tab().start_rename(extensions);
            }
            AppAction::CommitRename(text) => self.commit_rename(&text),
            AppAction::CancelRename => self.tab().rename = None,
            AppAction::Delete { permanent } => {
                let paths = self.tab().selected_paths();
                if !paths.is_empty() {
                    // There is no second Recycle Bin behind the first.
                    if paths.iter().any(|p| recycle_bin::is_stored(p)) {
                        let items = match paths.len() {
                            1 => "this item".to_owned(),
                            count => format!("these {count} items"),
                        };
                        self.question = Some(Question {
                            title: "Delete permanently",
                            text: format!(
                                "Are you sure you want to permanently delete {items}? You can't undo this."
                            ),
                            button: "Delete",
                            request: FileOpRequest::Delete {
                                paths,
                                permanent: true,
                            },
                        });
                    } else {
                        self.file_op(FileOpRequest::Delete { paths, permanent });
                    }
                }
            }
            AppAction::Restore(items) => {
                if items.is_empty() {
                    return;
                }
                let count = items.len();
                let request = FileOpRequest::Restore(items);
                if self.tab().selected_count == 0 && count > 1 {
                    self.question = Some(Question {
                        title: "Restore all items",
                        text: format!("Are you sure you want to restore all {count} items?"),
                        button: "Restore",
                        request,
                    });
                } else {
                    self.file_op(request);
                }
            }
            AppAction::EmptyRecycleBin => {
                self.question = Some(Question {
                    title: "Empty Recycle Bin",
                    text: "Are you sure you want to permanently delete everything in the Recycle Bin? You can't undo this.".to_owned(),
                    button: "Empty",
                    request: FileOpRequest::EmptyRecycleBin,
                });
            }
            AppAction::Undo => {
                if let Some(action) = self.undo.pop() {
                    self.file_op(FileOpRequest::Undo(action));
                }
            }
            AppAction::Redo => {
                if let Some(action) = self.redo.pop() {
                    self.file_op(FileOpRequest::Redo(action));
                }
            }
            AppAction::SelectAll => self.tab().select_all(),
            AppAction::SelectNone => self.tab().clear_selection(),
            AppAction::InvertSelection => self.tab().invert_selection(),
            AppAction::CopyPath(paths) => {
                if let Err(error) = set_clipboard_text(&paths_to_clipboard_text(&paths)) {
                    self.show_error("Copy as path", &error);
                }
            }
            AppAction::CopySelectedPaths => {
                let paths = self.selection_or_folder();
                if !paths.is_empty() && !self.tab().is_recycle_bin() {
                    self.perform(ctx, AppAction::CopyPath(paths));
                }
            }
            AppAction::OpenInTerminal(path) => {
                self.workers
                    .shell_action(move || shell::open_in_terminal(&path));
            }
            AppAction::OpenInExplorer(path) => {
                self.workers
                    .shell_action(move || shell::open_in_explorer(&path));
            }
            AppAction::OpenWith { path, app_id } => shell::open_with(path, app_id),
            AppAction::ChooseApp(path) => shell::choose_app(path, self.owner()),
            AppAction::Share => {
                let paths = self.tab().selected_paths();
                if self.tab().is_recycle_bin() {
                    return;
                }
                self.window_task(move |hwnd| shell::share(&paths, hwnd));
            }
            AppAction::ShowProperties(paths) => {
                self.window_task(move |hwnd| shell::show_properties(paths, hwnd));
            }
            AppAction::ShowSelectedProperties => {
                let paths = self.selection_or_folder();
                if !paths.is_empty() {
                    self.perform(ctx, AppAction::ShowProperties(paths));
                }
            }
            AppAction::Pin(path) => self.workers.change_quick_access(path, true),
            AppAction::Unpin(path) => self.workers.change_quick_access(path, false),
            AppAction::StartDrag(paths) => {
                let is_recycled = paths.iter().any(|p| recycle_bin::is_stored(p));
                if !paths.is_empty() && !is_recycled && !drag_drop::is_dragging_out() {
                    window::post_task(self.hwnd, move |hwnd| drag_drop::drag_files(hwnd, paths));
                }
            }

            // ---- Menus
            AppAction::OpenContextMenu { pos, target } => self.open_context_menu(pos, target),
            AppAction::ShowNativeMenu { folder, paths, pos } => {
                self.show_native_menu(ctx, folder, paths, pos);
            }
            AppAction::ShowNativeMenuAtFocus => {
                let folder = self.tab().path.clone();
                let paths = self.tab().selected_paths();
                let is_recycled = self.tab().is_recycle_bin() && !paths.is_empty();
                if places::is_virtual(&folder) && !is_recycled {
                    return;
                }
                let pos = match self.ui.focus_rect {
                    Some(rect) if !paths.is_empty() => rect.left_center() + egui::vec2(24.0, 0.0),
                    _ => ctx.content_rect().center(),
                };
                self.show_native_menu(ctx, folder, paths, pos);
            }
        }
    }

    // ---- Tabs ----------------------------------------------------------------------------

    fn close_tab(&mut self, ctx: &Context, index: usize) {
        if self.tabs.len() == 1 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let mut tab = self.tabs.remove(index);
        tab.stop_loading();
        self.closed_tabs.push(tab.path);
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            // The neighbour takes over. Go through `select_tab`, so it gets loaded.
            let next = index.min(self.tabs.len() - 1);
            self.active = usize::MAX;
            self.activate_after_close(next);
        }
    }

    fn activate_after_close(&mut self, index: usize) {
        self.active = index;
        let kind = if self.tabs[index].generation == 0 {
            LoadKind::Fresh
        } else {
            LoadKind::Reload
        };
        self.load(index, kind);
    }

    fn keep_tabs(&mut self, id: u64, keep: impl Fn(usize, usize) -> bool) {
        let Some(kept) = self.tab_index(id) else {
            return;
        };
        let active = self.tab().id;
        let mut index = 0;
        let mut closed = Vec::new();
        self.tabs.retain_mut(|tab| {
            let stays = keep(index, kept);
            index += 1;
            if !stays {
                tab.stop_loading();
                closed.push(tab.path.clone());
            }
            stays
        });
        self.closed_tabs.append(&mut closed);
        match self.tab_index(active) {
            Some(index) => self.active = index,
            None => {
                let index = self.tab_index(id).unwrap_or(0);
                self.activate_after_close(index);
            }
        }
    }

    // ---- Opening -------------------------------------------------------------------------

    fn is_folder(&self, path: &Path) -> bool {
        let tab = &self.tabs[self.active];
        let known = tab
            .entries
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.is_dir);
        let quick = || {
            let mut items = self.places.quick.iter();
            items.find(|q| q.path == path).map(|q| q.is_dir)
        };
        places::is_virtual(path)
            || places::is_network_server(path)
            || known.or_else(quick).unwrap_or_else(|| path.is_dir())
    }

    fn open(&mut self, paths: Vec<PathBuf>) {
        // Deleted items have to be restored before they can be used.
        if paths.iter().any(|p| recycle_bin::is_stored(p)) {
            self.window_task(move |hwnd| shell::show_properties(paths, hwnd));
            return;
        }
        let (folders, files): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| self.is_folder(p));
        for file in files {
            let is_shortcut = file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
            if !is_shortcut {
                shell::open_file(file, self.owner());
                continue;
            }
            // Shortcuts to folders open here, not in another window.
            let (events, owner, tab_id) = (self.workers.events(), self.owner(), self.tab().id);
            self.workers.shell_action(move || {
                match shell::shortcut_folder(&file) {
                    Some(folder) => events.send(BgEvent::AddressResolved {
                        tab_id,
                        result: Ok(AddressTarget::Folder(folder)),
                    }),
                    None => shell::open_file(file, owner),
                }
                Ok(())
            });
        }
        let mut folders = folders.into_iter();
        if let Some(first) = folders.next() {
            self.navigate(self.active, first);
        }
        for folder in folders {
            self.add_tab(folder);
        }
    }

    fn set_search(&mut self, text: &str) {
        let query = text.trim();
        let index = self.active;
        let tab = self.tab();
        tab.search_changed = None;
        tab.search_text = text.to_owned();
        let wanted = (!query.is_empty()).then(|| query.to_owned());
        if tab.search_query == wanted {
            return;
        }
        tab.search_query = wanted;
        tab.scroll_target = Some(egui::Vec2::ZERO);
        self.load(index, LoadKind::Fresh);
    }

    fn set_sort(&mut self, sort: SortConfig) {
        let tab = self.tab();
        tab.sort = sort;
        tab.sort_entries();
        tab.scroll_to_focus = true;
        // Search results are a list of their own, not the folder.
        if tab.search_query.is_none() {
            let folder = tab.path.clone();
            self.adopt_saved_sorts();
            self.settings.remember_sort(&folder, sort);
        }
    }

    // ---- Files ---------------------------------------------------------------------------

    /// The current folder, if files can be put there.
    fn writable_folder(&mut self) -> Option<PathBuf> {
        let tab = self.tab();
        let is_folder = !places::is_virtual(&tab.path)
            && !places::is_network_server(&tab.path)
            && tab.search_query.is_none();
        is_folder.then(|| tab.path.clone())
    }

    fn selection_or_folder(&mut self) -> Vec<PathBuf> {
        let paths = self.tab().selected_paths();
        if paths.is_empty() && !places::is_virtual(&self.tab().path) {
            vec![self.tab().path.clone()]
        } else {
            paths
        }
    }

    fn put_on_clipboard(&mut self, effect: DropEffect) {
        let paths = self.tab().selected_paths();
        if paths.is_empty() || self.tab().is_recycle_bin() {
            return;
        }
        match set_clipboard_files(&paths, effect) {
            Ok(()) => {
                self.clipboard_changed();
                if effect == DropEffect::Move {
                    self.cut = paths.into_iter().collect();
                }
            }
            Err(error) => self.show_error("Clipboard", &error),
        }
    }

    fn paste(&mut self, dest_dir: PathBuf) {
        let files = match get_clipboard_files() {
            Ok(Some(files)) => files,
            Ok(None) => return,
            Err(error) => {
                self.show_error("Clipboard", &error);
                return;
            }
        };
        let request = if files.effect == DropEffect::Move {
            FileOpRequest::Move {
                sources: files.paths,
                dest_dir,
                clear_clipboard: Some(clipboard_sequence()),
            }
        } else {
            FileOpRequest::Copy {
                sources: files.paths,
                dest_dir,
            }
        };
        self.file_op(request);
    }

    fn commit_rename(&mut self, text: &str) {
        let tab = self.tab();
        let Some(rename) = tab.rename.take() else {
            return;
        };
        let text = text.trim();
        let Some(index) = tab.index_of(Some(&rename.path)) else {
            return;
        };
        let new_name = format!("{text}{}", rename.hidden_suffix);
        if text.is_empty() || new_name == tab.entries[index].name {
            return;
        }
        let others: Vec<&FileEntry> = tab
            .selected_entries()
            .filter(|e| e.path != rename.path)
            .collect();
        let items = if tab.selected.contains(&rename.path) && !others.is_empty() {
            number_names(&tab.entries[index], &others, &new_name)
        } else {
            vec![(rename.path.clone(), new_name)]
        };
        // Show the new names right away. The folder is read again once they are real.
        for (path, name) in &items {
            if let Some(index) = tab.index_of(Some(path)) {
                tab.entries[index].name.clone_from(name);
            }
        }
        self.file_op(FileOpRequest::Rename(items));
    }

    // ---- Windows -------------------------------------------------------------------------

    /// Run something that needs the window's own message loop.
    fn window_task(&self, task: impl FnOnce(isize) -> MicaResult<()> + Send + 'static) {
        let events = self.workers.events();
        window::post_task(self.hwnd, move |hwnd| {
            if let Err(error) = task(hwnd) {
                events.send(BgEvent::ShellFailed { error });
            }
        });
    }

    fn show_native_menu(
        &self,
        ctx: &Context,
        folder: PathBuf,
        paths: Vec<PathBuf>,
        pos: egui::Pos2,
    ) {
        let ppp = ctx.pixels_per_point();
        let (x, y) = ((pos.x * ppp) as i32, (pos.y * ppp) as i32);
        let events = self.workers.events();
        self.window_task(move |hwnd| {
            let (x, y) = window::to_screen(hwnd, x, y);
            let verb = native_menu::show(hwnd, &folder, &paths, x, y);
            // Without a verb the command already ran, and may have changed the folder.
            let (verb, paths) = verb.map_or_else(Default::default, |verb| (verb, paths));
            events.send(BgEvent::MenuVerb { verb, paths });
            Ok(())
        });
    }

    fn clipboard_changed(&mut self) {
        self.clipboard_sequence = clipboard_sequence();
        self.clipboard_has_files = true;
        self.cut.clear();
    }
}

/// Renaming several files gives them all the same name and a number, but every file keeps its
/// own extension.
pub fn number_names(
    first: &FileEntry,
    others: &[&FileEntry],
    new_name: &str,
) -> Vec<(PathBuf, String)> {
    let extension = |name: &str| match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot..].to_owned(),
        _ => String::new(),
    };
    let suffix = if first.is_dir {
        String::new()
    } else {
        extension(new_name)
    };
    let base = &new_name[..new_name.len() - suffix.len()];
    let mut items = vec![(first.path.clone(), format!("{base} (1){suffix}"))];
    for (index, entry) in others.iter().enumerate() {
        let own = if entry.is_dir {
            String::new()
        } else {
            extension(&entry.name)
        };
        items.push((entry.path.clone(), format!("{base} ({}){own}", index + 2)));
    }
    items
}
