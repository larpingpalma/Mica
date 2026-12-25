use crate::app::events::{AppAction, MenuTarget};
use crate::app::keyboard;
use crate::app::state::{LoadKind, TabState};
use crate::background::images::ImageCache;
use crate::background::messages::{AddressTarget, BgEvent, FileOpRequest, History, Places, TabId};
use crate::background::workers::BackgroundWorkers;
use crate::config::persistence::{LoadedSettings, save_settings, saved_folder_sorts};
use crate::config::settings::{AppSettings, SidePaneMode};
use crate::error::MicaError;
use crate::filesystem::navigation::nearest_existing;
use crate::filesystem::places;
use crate::filesystem::watcher::DirectoryWatcher;
use crate::theme::metrics::{
    COMMANDBAR_HEIGHT, MAX_PREVIEW_WIDTH, MAX_SIDEBAR_WIDTH, MIN_PREVIEW_WIDTH, MIN_SIDEBAR_WIDTH,
    NAVBAR_HEIGHT, STATUSBAR_HEIGHT, TITLEBAR_HEIGHT,
};
use crate::theme::{ThemeColors, apply_theme, fonts, motion};
use crate::ui::command_bar::{self, UndoLabels};
use crate::ui::widgets::{divider_v, interact};
use crate::ui::{
    Cx, UiState, context_menu, dialogs, file_view, navigation, side_pane, sidebar, status_bar,
    titlebar,
};
use crate::windows::clipboard::{clipboard_has_files, clipboard_sequence};
use crate::windows::drag_drop::{self, DropKind, DropZones};
use crate::windows::dwm::apply_dwm_attributes;
use crate::windows::file_operations::{Outcome, UndoAction};
use crate::windows::shell;
use crate::windows::window::{self, Placement};
use egui::{Context, CursorIcon, Popup, Rect, Sense, Ui, UiBuilder, ViewportCommand, pos2};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Start searching when nothing was typed for this long.
const SEARCH_DELAY: Duration = Duration::from_millis(350);
const SAVE_DELAY: Duration = Duration::from_secs(2);
const MAX_UNDO: usize = 50;
/// The file list is never narrower than this. The panes give way first.
const MIN_LIST_WIDTH: f32 = 260.0;

pub struct MicaExplorerApp {
    pub(super) hwnd: isize,
    pub(super) settings: AppSettings,
    saved_settings: AppSettings,
    save_at: Option<Instant>,
    colors: ThemeColors,

    pub(super) tabs: Vec<TabState>,
    pub(super) active: usize,
    next_tab_id: TabId,
    pub(super) closed_tabs: Vec<PathBuf>,

    pub(super) workers: BackgroundWorkers,
    images: ImageCache,
    watcher: Option<DirectoryWatcher>,
    pub(super) places: Places,
    places_loaded: Instant,
    was_focused: bool,

    pub(super) ui: UiState,
    menu_serial: u64,
    show_focus: bool,
    pub(super) cut: HashSet<PathBuf>,
    pub(super) clipboard_sequence: u32,
    pub(super) clipboard_has_files: bool,
    pub(super) undo: Vec<UndoAction>,
    pub(super) redo: Vec<UndoAction>,
    message: Option<(String, String)>,
    pub(super) question: Option<Question>,
    window_title: String,
}

/// Something that waits for a "yes".
pub(super) struct Question {
    pub title: &'static str,
    pub text: String,
    /// What the "yes" button says.
    pub button: &'static str,
    pub request: FileOpRequest,
}

impl MicaExplorerApp {
    pub fn new(ctx: &Context, hwnd: isize, loaded: LoadedSettings, start: Option<PathBuf>) -> Self {
        let settings = loaded.settings;
        fonts::install_system_fonts(ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);

        shell::initialize_ole();
        window::install(hwnd, ctx);
        drag_drop::register(hwnd);
        if let (Some(x), Some(y)) = (settings.window_x, settings.window_y) {
            window::set_placement(
                hwnd,
                Placement {
                    x: x as i32,
                    y: y as i32,
                    width: settings.window_width as i32,
                    height: settings.window_height as i32,
                    maximized: settings.window_maximized,
                },
            );
        }

        let colors = ThemeColors::resolve(settings.theme_mode, settings.backdrop_mode);
        let mut app = Self {
            hwnd,
            saved_settings: settings.clone(),
            settings,
            save_at: None,
            colors,
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 1,
            closed_tabs: Vec::new(),
            workers: BackgroundWorkers::new(ctx.clone()),
            images: ImageCache::new(ctx),
            watcher: DirectoryWatcher::new(ctx.clone()).ok(),
            places: Places::default(),
            places_loaded: Instant::now(),
            was_focused: true,
            ui: UiState::default(),
            menu_serial: 0,
            show_focus: false,
            cut: HashSet::new(),
            clipboard_sequence: 0,
            clipboard_has_files: false,
            undo: Vec::new(),
            redo: Vec::new(),
            message: loaded.warning.map(|text| ("Settings".to_owned(), text)),
            question: None,
            window_title: String::new(),
        };
        app.apply_colors(ctx);
        app.add_tab(start.unwrap_or_else(places::home));
        app.load(0, LoadKind::Fresh);
        app.workers.refresh_places();
        app.pin_old_favourites();
        app
    }

    /// Earlier versions kept their own list of pinned folders. Move it to Quick access.
    fn pin_old_favourites(&mut self) {
        for folder in std::mem::take(&mut self.settings.pinned_folders) {
            if folder.is_dir() {
                self.workers.change_quick_access(folder, true);
            }
        }
    }

    pub(super) fn apply_colors(&mut self, ctx: &Context) {
        self.colors = ThemeColors::resolve(self.settings.theme_mode, self.settings.backdrop_mode);
        apply_theme(ctx, &self.colors);
        apply_dwm_attributes(self.hwnd, self.colors.is_dark, self.settings.backdrop_mode);
        ctx.request_repaint();
    }

    pub(super) fn show_error(&mut self, title: &str, error: &MicaError) {
        if !matches!(error, MicaError::Cancelled) {
            self.message = Some((title.to_owned(), error.to_string()));
        }
    }

    // ---- Tabs ----------------------------------------------------------------------------

    pub(super) fn add_tab(&mut self, path: PathBuf) -> usize {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let sort = self.settings.sort_in(&path);
        let view_mode = self.settings.default_view_mode;
        self.tabs.push(TabState::new(id, path, sort, view_mode));
        self.tabs.len() - 1
    }

    pub(super) fn tab_index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub(super) fn tab(&mut self) -> &mut TabState {
        &mut self.tabs[self.active]
    }

    /// Start loading what a tab should show.
    pub(super) fn load(&mut self, index: usize, kind: LoadKind) {
        let tab = &mut self.tabs[index];
        // Search results keep the order they are in while the query changes.
        if kind == LoadKind::Fresh && tab.search_query.is_none() {
            tab.sort = self.settings.sort_in(&tab.path);
        }
        let (generation, cancel) = tab.begin_loading(kind);
        let show_hidden = self.settings.show_hidden;
        if let Some(query) = tab.search_query.clone() {
            self.workers.search(
                tab.id,
                generation,
                tab.path.clone(),
                query,
                show_hidden,
                cancel,
            );
        } else if places::is_home(&tab.path) || places::is_this_pc(&tab.path) {
            tab.entries.clear();
            tab.focus = tab.pending_select.pop();
            let _ = tab.finish_loading();
            self.places_loaded = Instant::now();
            self.workers.refresh_places();
        } else {
            self.workers.list_directory(
                tab.id,
                generation,
                tab.path.clone(),
                show_hidden,
                tab.sort,
                cancel,
            );
        }
        if index == self.active
            && kind == LoadKind::Fresh
            && let Some(watcher) = &mut self.watcher
        {
            // Watching starts again once the folder turned out to be reachable.
            watcher.watch(None);
        }
    }

    pub(super) fn select_tab(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.active {
            return;
        }
        self.tabs[self.active].address = None;
        self.active = index;
        let kind = if self.tabs[index].generation == 0 {
            LoadKind::Fresh
        } else {
            LoadKind::Reload
        };
        // Nobody watched the folder while the tab was in the background.
        if kind == LoadKind::Fresh || !self.tabs[index].loading {
            self.load(index, kind);
        }
    }

    // ---- Results from the background -----------------------------------------------------

    fn handle_events(&mut self, ctx: &Context) {
        while let Some(event) = self.workers.try_recv() {
            self.handle_event(ctx, event);
        }
    }

    fn current(&mut self, id: TabId, generation: u64) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| t.id == id && t.generation == generation && t.loading)
    }

    fn handle_event(&mut self, ctx: &Context, event: BgEvent) {
        match event {
            BgEvent::Entries {
                tab_id,
                generation,
                entries,
            } => {
                if let Some(index) = self.current(tab_id, generation) {
                    self.tabs[index].add_entries(entries);
                }
            }
            BgEvent::Completed { tab_id, generation } => {
                if let Some(index) = self.current(tab_id, generation) {
                    let tab = &mut self.tabs[index];
                    if tab.finish_loading() {
                        tab.start_rename(self.settings.show_extensions);
                    }
                    if index == self.active {
                        self.watch_active();
                    }
                }
            }
            BgEvent::Failed {
                tab_id,
                generation,
                error,
            } => {
                if let Some(index) = self.current(tab_id, generation) {
                    self.listing_failed(index, &error);
                }
            }
            BgEvent::Places(places) => self.places = places,
            BgEvent::AddressResolved { tab_id, result } => match result {
                Ok(AddressTarget::Folder(path)) => {
                    if let Some(index) = self.tab_index(tab_id) {
                        self.navigate(index, path);
                    }
                }
                Ok(AddressTarget::File(path)) => {
                    shell::open_file(path, self.hwnd);
                }
                Ok(AddressTarget::Launched) => {}
                Err(text) => self.message = Some(("File Explorer".to_owned(), text)),
            },
            BgEvent::Suggestions { input, folders } => {
                if let Some(editor) = &mut self.tab().address
                    && editor.text == input
                {
                    editor.suggestions = folders;
                    editor.highlighted = None;
                }
            }
            BgEvent::Subfolders { parent, folders } => {
                self.ui.subfolders.insert(parent, folders);
            }
            BgEvent::OpenWithApps { extension, apps } => {
                self.ui.open_with.insert(extension, apps);
            }
            BgEvent::TextPreview { path, text } => {
                if self.ui.preview.as_ref().is_some_and(|(p, _)| *p == path) {
                    self.ui.preview_text = text;
                    self.ui.preview_loaded = true;
                }
            }
            BgEvent::FileOpDone {
                tab_id,
                history,
                start_rename,
                outcome,
            } => self.file_op_done(tab_id, history, start_rename, outcome),
            BgEvent::FileOpFailed { error } => {
                self.show_error("The operation could not be completed", &error);
                self.reload_active();
            }
            BgEvent::ShellFailed { error } => self.show_error("Something went wrong", &error),
            BgEvent::MenuVerb { verb, paths } => {
                if verb == "rename" {
                    self.perform(ctx, AppAction::StartRename);
                } else if verb == "delete" {
                    self.perform(ctx, AppAction::Delete { permanent: true });
                } else if !paths.is_empty() {
                    self.perform(ctx, AppAction::Open(paths));
                } else {
                    self.reload_active();
                }
            }
        }
    }

    fn listing_failed(&mut self, index: usize, error: &MicaError) {
        let tab = &mut self.tabs[index];
        let was_reload = tab.load_kind == LoadKind::Reload;
        tab.stop_loading();
        if was_reload && matches!(error, MicaError::NotFound(_)) {
            // The folder was deleted while we were looking at it.
            let path = nearest_existing(&tab.path);
            self.navigate(index, path);
            return;
        }
        tab.entries.clear();
        tab.clear_selection();
        tab.error = Some(error.to_string());
    }

    fn file_op_done(
        &mut self,
        tab_id: TabId,
        history: History,
        start_rename: bool,
        outcome: Outcome,
    ) {
        if let Some(action) = outcome.undo {
            match history {
                History::New => {
                    self.redo.clear();
                    self.undo.push(action);
                }
                History::Undone => self.redo.push(action),
                History::Redone => self.undo.push(action),
            }
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        if let Some(index) = self.tab_index(tab_id) {
            let tab = &mut self.tabs[index];
            let is_here = |p: &PathBuf| p.parent() == Some(tab.path.as_path());
            if outcome.select.iter().any(is_here) {
                tab.pending_select = outcome.select;
                tab.pending_rename = start_rename;
            }
        }
        self.ui.forget_subfolders();
        self.reload_active();
        // The Recycle Bin may be full or empty now.
        self.workers.refresh_places();
    }

    pub(super) fn reload_active(&mut self) {
        if !self.active_shows_places() && self.tab().error.is_none() {
            // An interrupted first load has to start over, or the list would stay incomplete.
            let tab = self.tab();
            let kind = if tab.loading && tab.load_kind == LoadKind::Fresh {
                LoadKind::Fresh
            } else {
                LoadKind::Reload
            };
            self.load(self.active, kind);
        }
    }

    fn active_shows_places(&self) -> bool {
        let tab = &self.tabs[self.active];
        tab.search_query.is_none() && (places::is_home(&tab.path) || places::is_this_pc(&tab.path))
    }

    fn watch_active(&mut self) {
        let tab = &self.tabs[self.active];
        let can_watch = tab.search_query.is_none()
            && !places::is_virtual(&tab.path)
            && !places::is_network_server(&tab.path);
        if let Some(watcher) = &mut self.watcher {
            // Every drive has a folder for deleted items. Watch the one that is in use.
            let bin = (tab.is_recycle_bin().then(|| tab.entries.first()).flatten())
                .and_then(|e| e.path.parent());
            watcher.watch(can_watch.then_some(tab.path.as_path()).or(bin));
        }
    }

    // ---- Once per frame ------------------------------------------------------------------

    fn poll_system(&mut self, ctx: &Context) {
        if window::take_system_colors_changed() {
            self.apply_colors(ctx);
            self.images.clear();
        }
        if window::take_caption_pressed() {
            Popup::close_all(ctx);
            self.tab().address = None;
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        let sequence = clipboard_sequence();
        if sequence != self.clipboard_sequence {
            self.clipboard_sequence = sequence;
            self.clipboard_has_files = clipboard_has_files();
            self.cut.clear();
        }

        // Drives and Quick access can change while another window is in front.
        let focused = ctx.input(|i| i.focused);
        let refresh = Duration::from_secs(5);
        let is_due = self.active_shows_places() && self.places_loaded.elapsed() > refresh;
        if focused && (!self.was_focused || is_due) {
            self.places_loaded = Instant::now();
            self.workers.refresh_places();
            if !self.was_focused && self.tab().is_recycle_bin() && !self.tab().loading {
                self.reload_active();
            }
        }
        if focused && self.active_shows_places() {
            ctx.request_repaint_after(refresh + Duration::from_millis(100));
        }
        self.was_focused = focused;

        if let Some(watcher) = &mut self.watcher {
            match watcher.poll() {
                Ok(true) => {
                    self.ui.forget_subfolders();
                    self.reload_active();
                }
                Ok(false) => {}
                Err(wait) => ctx.request_repaint_after(wait),
            }
        }
        for drop in drag_drop::take_dropped() {
            if places::is_recycle_bin(&drop.dest_dir) {
                // Programs that only let go of a copy keep their files.
                if drop.kind == DropKind::Move {
                    self.file_op(FileOpRequest::Delete {
                        paths: drop.paths,
                        permanent: false,
                    });
                }
                continue;
            }
            let request = match drop.kind {
                DropKind::Copy => FileOpRequest::Copy {
                    sources: drop.paths,
                    dest_dir: drop.dest_dir,
                },
                DropKind::Move => FileOpRequest::Move {
                    sources: drop.paths,
                    dest_dir: drop.dest_dir,
                    clear_clipboard: None,
                },
                DropKind::Shortcut => FileOpRequest::Shortcuts {
                    sources: drop.paths,
                    dest_dir: drop.dest_dir,
                },
            };
            self.file_op(request);
        }

        // Search while typing.
        let tab = self.tab();
        if let Some(changed) = tab.search_changed {
            match SEARCH_DELAY.checked_sub(changed.elapsed()) {
                Some(wait) => ctx.request_repaint_after(wait),
                None => {
                    let text = tab.search_text.clone();
                    self.perform(ctx, AppAction::SetSearch(text));
                }
            }
        }

        let title = format!("{} - Mica", self.tab().title());
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    pub(super) fn file_op(&mut self, request: FileOpRequest) {
        let id = self.tab().id;
        self.workers.file_op(id, Some(self.hwnd), request);
    }

    fn remember_placement(&mut self) {
        if let Some(p) = window::placement(self.hwnd) {
            self.settings.window_x = Some(p.x as f32);
            self.settings.window_y = Some(p.y as f32);
            self.settings.window_width = p.width as f32;
            self.settings.window_height = p.height as f32;
            self.settings.window_maximized = p.maximized;
        }
    }

    fn save_if_changed(&mut self, ctx: &Context) {
        if self.settings == self.saved_settings {
            self.save_at = None;
            return;
        }
        // Wait for the end of a drag, instead of writing the file for every pixel.
        let due = *self
            .save_at
            .get_or_insert_with(|| Instant::now() + SAVE_DELAY);
        match due.checked_duration_since(Instant::now()) {
            Some(wait) => ctx.request_repaint_after(wait),
            None => self.save(),
        }
    }

    /// Take over what other windows remembered, so that they do not undo each other's changes.
    pub(super) fn adopt_saved_sorts(&mut self) {
        if self.settings.folder_sorts == self.saved_settings.folder_sorts
            && let Some(sorts) = saved_folder_sorts()
        {
            self.saved_settings.folder_sorts.clone_from(&sorts);
            self.settings.folder_sorts = sorts;
        }
    }

    fn save(&mut self) {
        self.adopt_saved_sorts();
        self.remember_placement();
        self.saved_settings = self.settings.clone();
        self.save_at = None;
        if let Err(error) = save_settings(&self.settings) {
            self.show_error("Settings", &error);
        }
    }

    // ---- Drawing -------------------------------------------------------------------------

    fn draw(&mut self, ui: &mut Ui, keys: bool, actions: &mut Vec<AppAction>) {
        let full = ui.max_rect();
        let mut drops = DropZones::default();
        let undo = UndoLabels {
            undo: self.undo.last().map(|a| a.label().to_owned()),
            redo: self.redo.last().map(|a| a.label().to_owned()),
        };
        self.ui.focus_rect = None;
        let active_id = self.tabs[self.active].id;
        let mode = self.settings.side_pane_mode;

        // Horizontal strips from the top, the status bar at the bottom.
        let strip = |top: f32, height: f32| {
            Rect::from_min_max(
                pos2(full.left(), full.top() + top),
                pos2(full.right(), full.top() + top + height),
            )
        };
        let title = strip(0.0, TITLEBAR_HEIGHT);
        let nav = strip(TITLEBAR_HEIGHT, NAVBAR_HEIGHT);
        let commands = strip(TITLEBAR_HEIGHT + NAVBAR_HEIGHT, COMMANDBAR_HEIGHT);
        let status = Rect::from_min_max(
            pos2(full.left(), full.bottom() - STATUSBAR_HEIGHT),
            full.max,
        );
        let middle = Rect::from_min_max(commands.left_bottom(), status.right_top());

        // The panes on the sides only get what the file list can spare.
        let spare = middle.width() - MIN_LIST_WIDTH;
        let sidebar_width = self.settings.sidebar_width.min(spare).max(0.0);
        let sidebar_width = if sidebar_width < MIN_SIDEBAR_WIDTH {
            0.0
        } else {
            sidebar_width.round()
        };
        let pane_width = if mode == SidePaneMode::None {
            0.0
        } else {
            self.settings.preview_width.min(spare - sidebar_width)
        };
        let pane_width = if pane_width < 140.0 {
            0.0
        } else {
            pane_width.round()
        };
        let side = Rect::from_min_max(
            middle.min,
            pos2(middle.left() + sidebar_width, middle.bottom()),
        );
        let pane = Rect::from_min_max(pos2(middle.right() - pane_width, middle.top()), middle.max);
        let list = Rect::from_min_max(side.right_top(), pane.left_bottom());

        let mut cx = Cx {
            state: &mut self.ui,
            colors: self.colors,
            settings: &mut self.settings,
            places: &self.places,
            images: &mut self.images,
            workers: &self.workers,
            actions,
            drops: &mut drops,
            drag: drag_drop::hover(),
            cut: &self.cut,
            clipboard_has_files: self.clipboard_has_files,
            keys,
            show_focus: self.show_focus,
        };
        let cx = &mut cx;
        let hwnd = self.hwnd;
        area(ui, title, "title", |ui| {
            titlebar::show(ui, cx, &self.tabs, active_id, hwnd);
        });
        let tab_count = self.tabs.len();
        let tab = &mut self.tabs[self.active];
        area(ui, nav, "navigation", |ui| navigation::show(ui, cx, tab));
        area(ui, commands, "commands", |ui| {
            command_bar::show(ui, cx, tab, &undo);
        });
        if side.width() > 0.0 {
            area(ui, side, "sidebar", |ui| sidebar::show(ui, cx, tab));
        }
        area(ui, list, "files", |ui| file_view::show(ui, cx, tab));
        let pane_open =
            motion::openness(ui.ctx(), egui::Id::unique("side-pane"), pane.width() > 0.0);
        if pane.width() > 0.0 {
            area(ui, pane, "side-pane", |ui| {
                side_pane::show(ui, cx, tab, mode, pane_open);
            });
        }
        area(ui, status, "status", |ui| status_bar::show(ui, cx, tab));

        // The lines between the panes can be dragged.
        let divider = cx.colors.divider;
        if side.width() > 0.0 {
            divider_v(ui.painter(), side.right(), side.y_range().into(), divider);
            if let Some(x) = splitter(ui, side.right(), middle, "sidebar-edge") {
                let width = (x - middle.left()).clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
                cx.settings.sidebar_width = width.min(spare - pane_width).round();
            }
        }
        if pane.width() > 0.0 {
            divider_v(ui.painter(), pane.left(), pane.y_range().into(), divider);
            if let Some(x) = splitter(ui, pane.left(), middle, "pane-edge") {
                let width = (middle.right() - x).clamp(MIN_PREVIEW_WIDTH, MAX_PREVIEW_WIDTH);
                cx.settings.preview_width = width.min(spare - sidebar_width).round();
            }
        }

        context_menu::show(ui.ctx(), cx, tab, tab_count);
        self.show_focus = cx.show_focus;
        drops.publish(ui.ctx().pixels_per_point());
    }

    pub(super) fn open_context_menu(&mut self, pos: egui::Pos2, target: MenuTarget) {
        self.menu_serial += 1;
        self.ui.context_menu = Some(context_menu::ContextMenu {
            pos,
            target,
            serial: self.menu_serial,
        });
    }
}

fn area(ui: &mut Ui, rect: Rect, salt: &str, content: impl FnOnce(&mut Ui)) {
    let builder = UiBuilder::new().id_salt(salt).max_rect(rect);
    ui.scope_builder(builder, |ui| {
        ui.set_clip_rect(rect.intersect(ui.clip_rect()));
        content(ui);
    });
}

/// Where a line between two panes was dragged to.
fn splitter(ui: &Ui, x: f32, middle: Rect, id: &str) -> Option<f32> {
    let rect = Rect::from_x_y_ranges(x - 3.0..=x + 3.0, middle.y_range());
    let response = interact(ui, rect, id, Sense::DRAG);
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    response
        .dragged()
        .then(|| response.interact_pointer_pos().map(|p| p.x))
        .flatten()
}

/// What the window calls.
impl MicaExplorerApp {
    /// Adjust what was typed and clicked before a frame is made from it.
    pub fn prepare_input(&self, ctx: &Context, input: &mut egui::RawInput) {
        if ctx.egui_wants_keyboard_input() {
            keyboard::restore_text_clipboard(&mut input.events);
        }
    }

    /// Icons and thumbnails have to be loaded again.
    pub fn forget_images(&mut self) {
        self.images.clear();
    }

    /// Handle everything new and lay out one frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.images.poll(&ctx);
        self.handle_events(&ctx);
        self.poll_system(&ctx);

        // Decide before drawing who gets the keyboard. A menu that closes on Escape must not
        // also clear the selection, and Enter in a text field must not open a file.
        let is_typing = ctx.egui_wants_keyboard_input();
        let has_menu = Popup::is_any_open(&ctx) || self.ui.context_menu.is_some();
        let has_focus = ctx.memory(|m| m.focused().is_some());
        let has_dialog = self.message.is_some() || self.question.is_some();
        let keys = !is_typing && !has_menu && !has_dialog;
        let mut actions = if !has_dialog {
            keyboard::collect(&ctx, keys)
        } else {
            Vec::new()
        };
        if keys && ctx.input(|i| i.pointer.any_pressed()) && has_focus {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        self.draw(ui, keys && !has_focus, &mut actions);
        if has_dialog {
            // Screen readers can still reach what lies behind it.
            actions.clear();
        }

        if let Some((title, text)) = &self.message
            && dialogs::show_message(&ctx, title, text, &self.colors)
        {
            self.message = None;
        }
        if let Some(q) = &self.question
            && let Some(yes) = dialogs::ask(&ctx, q.title, &q.text, q.button, &self.colors)
            && let Some(question) = self.question.take()
            && yes
        {
            self.file_op(question.request);
        }
        if !actions.is_empty() {
            for action in actions {
                self.perform(&ctx, action);
            }
            ctx.request_repaint();
        }
        self.save_if_changed(&ctx);
    }

    pub fn on_exit(&mut self) {
        self.save();
        window::hide(self.hwnd);
        // Copying goes on until it is done, with the progress window of Windows.
        let workers = &self.workers;
        window::pump_messages_while(|| workers.has_active_ops());
    }
}
