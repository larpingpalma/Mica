//! The menus behind a right click.

use crate::app::events::{AppAction, MenuTarget};
use crate::app::state::TabState;
use crate::filesystem::metadata::FileEntry;
use crate::filesystem::places;
use crate::ui::Cx;
use crate::ui::command_bar::{ViewFlags, new_items, sort_items, view_items};
use crate::ui::icons::Icon;
use crate::ui::menu::{self, Item, Menu, icon_row, separator};
use crate::windows::shell::{NewItemType, OpenWithApp};
use crate::windows::shell_image::ImageSource;
use egui::{Context, LayerId, Order, Popup, PopupKind, Pos2, Ui};
use std::path::{Path, PathBuf};

const WIDTH: f32 = 300.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenu {
    pub pos: Pos2,
    pub target: MenuTarget,
    /// Counts up, so a menu opened elsewhere does not reuse the size of the old one.
    pub serial: u64,
}

pub fn show(ctx: &Context, cx: &mut Cx, tab: &TabState, tab_count: usize) {
    let Some(ContextMenu {
        pos,
        target,
        serial,
    }) = cx.state.context_menu.clone()
    else {
        return;
    };
    let mut open = true;
    let id = egui::Id::unique(("context-menu", serial));
    let layer = LayerId::new(Order::Middle, id.with("anchor"));
    let popup = Popup::new(id, ctx.clone(), pos, layer)
        .kind(PopupKind::Menu)
        .align(egui::RectAlign::BOTTOM_START)
        .open_bool(&mut open);

    let mut actions = Vec::new();
    match target {
        MenuTarget::Selection => selection_menu(popup, cx, tab, pos, &mut actions),
        MenuTarget::Background => background_menu(popup, cx, tab, pos, &mut actions),
        MenuTarget::Place {
            path,
            is_dir,
            pinned,
        } => place_menu(popup, cx, tab, pos, &path, is_dir, pinned, &mut actions),
        MenuTarget::Tab(id) => tab_menu(popup, cx, id, tab_count, &mut actions),
    }
    if !open {
        cx.state.context_menu = None;
    }
    cx.actions.append(&mut actions);
}

fn selection_menu(
    popup: Popup<'_>,
    cx: &mut Cx,
    tab: &TabState,
    pos: Pos2,
    actions: &mut Vec<AppAction>,
) {
    let selected: Vec<&FileEntry> = tab.selected_entries().collect();
    let Some(first) = selected.first().copied() else {
        cx.state.context_menu = None;
        return;
    };
    if tab.is_recycle_bin() {
        recycled_menu(popup, cx, tab, pos, actions);
        return;
    }
    let paths = tab.selected_paths();
    let is_single = selected.len() == 1;
    let all_folders = selected.iter().all(|e| e.is_dir);
    let single_file = is_single && !first.is_dir;
    let is_program = matches!(
        first.extension.as_str(),
        "exe" | "com" | "bat" | "cmd" | "msi" | "lnk"
    );
    let apps = if single_file && !is_program {
        cx.open_with_apps(&first.extension)
    } else {
        Vec::new()
    };
    let is_pinned = cx
        .places
        .quick
        .iter()
        .any(|q| q.pinned && q.path == first.path);
    let is_search = tab.search_query.is_some();
    let can_change = !places::is_network(&tab.path) && !places::is_network_server(&tab.path);
    let open_icon = first.icon_source();

    menu::show(popup, WIDTH, cx.colors, cx.images, |ui, menu| {
        let icons = [
            (Icon::Cut, "Cut (Ctrl+X)", can_change),
            (Icon::Copy, "Copy (Ctrl+C)", can_change),
            (Icon::Rename, "Rename (F2)", can_change),
            (Icon::Share, "Share", !first.is_dir),
            (Icon::Delete, "Delete (Delete)", can_change),
        ];
        match icon_row(ui, &menu.colors, &icons) {
            Some(0) => actions.push(AppAction::Cut),
            Some(1) => actions.push(AppAction::Copy),
            Some(2) => actions.push(AppAction::StartRename),
            Some(3) => actions.push(AppAction::Share),
            Some(4) => {
                let permanent = ui.input(|i| i.modifiers.shift);
                actions.push(AppAction::Delete { permanent });
            }
            _ => {}
        }
        separator(ui, &menu.colors);

        let mut open = Item::new("Open").shortcut("Enter");
        if is_single && first.is_dir {
            open = open.icon(Icon::FOLDER);
        } else {
            open = open.image(Some(&open_icon));
        }
        if open.clicked(ui, menu) {
            actions.push(AppAction::Open(paths.clone()));
        }
        if all_folders {
            if Item::new("Open in new tab")
                .icon(Icon::NEW_TAB)
                .clicked(ui, menu)
            {
                actions.extend(paths.iter().cloned().map(AppAction::OpenInNewTab));
            }
            if is_single
                && Item::new("Open in new window")
                    .icon(Icon::NEW_WINDOW)
                    .clicked(ui, menu)
            {
                actions.push(AppAction::NewWindow(first.path.clone()));
            }
        }
        if single_file && !is_program {
            open_with_menu(ui, menu, &apps, &first.path, actions);
        }
        if is_search
            && is_single
            && let Some(folder) = first.path.parent()
            && Item::new("Open file location")
                .icon(Icon::FOLDER)
                .clicked(ui, menu)
        {
            actions.push(AppAction::Navigate(folder.to_path_buf()));
        }
        if is_single && first.is_dir && can_change {
            pin_item(ui, menu, &first.path, is_pinned, actions);
        }
        separator(ui, &menu.colors);
        if Item::new("Copy as path")
            .icon(Icon::COPY_PATH)
            .shortcut("Ctrl+Shift+C")
            .clicked(ui, menu)
        {
            actions.push(AppAction::CopyPath(paths.clone()));
        }
        if is_single
            && first.is_dir
            && Item::new("Open in Terminal")
                .icon(Icon::TERMINAL)
                .clicked(ui, menu)
        {
            actions.push(AppAction::OpenInTerminal(first.path.clone()));
        }
        if Item::new("Properties")
            .icon(Icon::PROPERTIES)
            .shortcut("Alt+Enter")
            .clicked(ui, menu)
        {
            actions.push(AppAction::ShowProperties(paths.clone()));
        }
        separator(ui, &menu.colors);
        more_options(ui, menu, &tab.path, &paths, pos, actions);
    });
}

/// For deleted items.
fn recycled_menu(
    popup: Popup<'_>,
    cx: &mut Cx,
    tab: &TabState,
    pos: Pos2,
    actions: &mut Vec<AppAction>,
) {
    let paths = tab.selected_paths();
    menu::show(popup, WIDTH, cx.colors, cx.images, |ui, menu| {
        if Item::new("Restore").icon(Icon::UNDO).clicked(ui, menu) {
            actions.push(AppAction::Restore(tab.items_to_restore()));
        }
        if Item::new("Delete permanently")
            .icon(Icon::Delete)
            .shortcut("Delete")
            .clicked(ui, menu)
        {
            actions.push(AppAction::Delete { permanent: true });
        }
        separator(ui, &menu.colors);
        if Item::new("Properties")
            .icon(Icon::PROPERTIES)
            .shortcut("Alt+Enter")
            .clicked(ui, menu)
        {
            actions.push(AppAction::ShowProperties(paths.clone()));
        }
        separator(ui, &menu.colors);
        more_options(ui, menu, &tab.path, &paths, pos, actions);
    });
}

fn empty_bin_item(ui: &mut Ui, menu: &mut Menu, enabled: bool, actions: &mut Vec<AppAction>) {
    if Item::new("Empty Recycle Bin")
        .icon(Icon::RECYCLE_BIN)
        .enabled(enabled)
        .clicked(ui, menu)
    {
        actions.push(AppAction::EmptyRecycleBin);
    }
}

fn open_with_menu(
    ui: &mut Ui,
    menu: &mut Menu,
    apps: &[OpenWithApp],
    path: &Path,
    actions: &mut Vec<AppAction>,
) {
    Item::new("Open with")
        .icon(Icon::OPEN_WITH)
        .submenu(ui, menu, 260.0, |ui, menu| {
            for app in apps {
                let image = app
                    .icon
                    .as_ref()
                    .map(|(file, index)| ImageSource::Program(file.clone(), *index));
                if Item::new(&app.name).image(image.as_ref()).clicked(ui, menu) {
                    actions.push(AppAction::OpenWith {
                        path: path.to_path_buf(),
                        app_id: app.id.clone(),
                    });
                }
            }
            if !apps.is_empty() {
                separator(ui, &menu.colors);
            }
            if Item::new("Choose another app").clicked(ui, menu) {
                actions.push(AppAction::ChooseApp(path.to_path_buf()));
            }
        });
}

fn pin_item(ui: &mut Ui, menu: &mut Menu, path: &Path, pinned: bool, actions: &mut Vec<AppAction>) {
    if pinned {
        if Item::new("Unpin from Quick access")
            .icon(Icon::UNPIN)
            .clicked(ui, menu)
        {
            actions.push(AppAction::Unpin(path.to_path_buf()));
        }
    } else if Item::new("Pin to Quick access")
        .icon(Icon::PIN)
        .clicked(ui, menu)
    {
        actions.push(AppAction::Pin(path.to_path_buf()));
    }
}

/// The complete menu of Windows, with the entries that other programs added.
fn more_options(
    ui: &mut Ui,
    menu: &mut Menu,
    folder: &Path,
    paths: &[PathBuf],
    pos: Pos2,
    actions: &mut Vec<AppAction>,
) {
    if Item::new("Show more options")
        .icon(Icon::MORE_OPTIONS)
        .shortcut("Shift+F10")
        .clicked(ui, menu)
    {
        actions.push(AppAction::ShowNativeMenu {
            folder: folder.to_path_buf(),
            paths: paths.to_vec(),
            pos,
        });
    }
}

fn background_menu(
    popup: Popup<'_>,
    cx: &mut Cx,
    tab: &TabState,
    pos: Pos2,
    actions: &mut Vec<AppAction>,
) {
    let flags = ViewFlags::new(cx);
    let types: Vec<NewItemType> = cx.places.new_types.clone();
    let can_paste = cx.clipboard_has_files;
    let is_folder = !places::is_virtual(&tab.path)
        && !places::is_network_server(&tab.path)
        && tab.search_query.is_none();
    menu::show(popup, WIDTH, cx.colors, cx.images, |ui, menu| {
        Item::new("View")
            .icon(Icon::View)
            .submenu(ui, menu, 260.0, |ui, menu| {
                view_items(ui, menu, tab, flags, actions);
            });
        Item::new("Sort by")
            .icon(Icon::Sort)
            .submenu(ui, menu, 200.0, |ui, menu| {
                sort_items(ui, menu, tab, actions);
            });
        if Item::new("Refresh")
            .icon(Icon::REFRESH)
            .shortcut("F5")
            .clicked(ui, menu)
        {
            actions.push(AppAction::Refresh);
        }
        if tab.is_recycle_bin() {
            let any = !tab.entries.is_empty();
            separator(ui, &menu.colors);
            if Item::new("Restore all items")
                .icon(Icon::UNDO)
                .enabled(any)
                .clicked(ui, menu)
            {
                actions.push(AppAction::Restore(tab.items_to_restore()));
            }
            empty_bin_item(ui, menu, any, actions);
        }
        if !is_folder {
            return;
        }
        separator(ui, &menu.colors);
        if Item::new("Paste")
            .icon(Icon::Paste)
            .shortcut("Ctrl+V")
            .enabled(can_paste)
            .clicked(ui, menu)
        {
            actions.push(AppAction::Paste);
        }
        if Item::new("Paste shortcut")
            .icon(Icon::SHORTCUT)
            .enabled(can_paste)
            .clicked(ui, menu)
        {
            actions.push(AppAction::PasteShortcut);
        }
        Item::new("New")
            .icon(Icon::New)
            .submenu(ui, menu, 260.0, |ui, menu| {
                new_items(ui, menu, &types, actions);
            });
        separator(ui, &menu.colors);
        if Item::new("Open in Terminal")
            .icon(Icon::TERMINAL)
            .clicked(ui, menu)
        {
            actions.push(AppAction::OpenInTerminal(tab.path.clone()));
        }
        if Item::new("Open in File Explorer")
            .icon(Icon::EXPLORER)
            .clicked(ui, menu)
        {
            actions.push(AppAction::OpenInExplorer(tab.path.clone()));
        }
        if Item::new("Properties")
            .icon(Icon::PROPERTIES)
            .shortcut("Alt+Enter")
            .clicked(ui, menu)
        {
            actions.push(AppAction::ShowProperties(vec![tab.path.clone()]));
        }
        separator(ui, &menu.colors);
        more_options(ui, menu, &tab.path, &[], pos, actions);
    });
}

#[allow(clippy::too_many_arguments)]
fn place_menu(
    popup: Popup<'_>,
    cx: &mut Cx,
    tab: &TabState,
    pos: Pos2,
    path: &Path,
    is_dir: bool,
    pinned: bool,
    actions: &mut Vec<AppAction>,
) {
    let is_virtual = places::is_virtual(path);
    let bin_has_items = cx.places.bin_has_items;
    let can_paste = cx.clipboard_has_files;
    let is_frequent = !pinned && cx.places.quick.iter().any(|q| q.path == path);
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let apps = if is_dir {
        Vec::new()
    } else {
        cx.open_with_apps(&extension)
    };
    let parent = path.parent().map(Path::to_path_buf);
    menu::show(popup, WIDTH, cx.colors, cx.images, |ui, menu| {
        let icon = if is_dir { Icon::FOLDER } else { Icon::OPEN };
        if Item::new("Open").icon(icon).clicked(ui, menu) {
            actions.push(AppAction::Open(vec![path.to_path_buf()]));
        }
        if is_dir {
            if Item::new("Open in new tab")
                .icon(Icon::NEW_TAB)
                .clicked(ui, menu)
            {
                actions.push(AppAction::OpenInNewTab(path.to_path_buf()));
            }
            if Item::new("Open in new window")
                .icon(Icon::NEW_WINDOW)
                .clicked(ui, menu)
            {
                actions.push(AppAction::NewWindow(path.to_path_buf()));
            }
        } else {
            open_with_menu(ui, menu, &apps, path, actions);
            if let Some(parent) = &parent
                && Item::new("Open file location")
                    .icon(Icon::FOLDER)
                    .clicked(ui, menu)
            {
                actions.push(AppAction::Navigate(parent.clone()));
            }
        }
        if places::is_recycle_bin(path) {
            separator(ui, &menu.colors);
            empty_bin_item(ui, menu, bin_has_items, actions);
        }
        if is_virtual {
            return;
        }
        separator(ui, &menu.colors);
        if is_dir {
            pin_item(ui, menu, path, pinned, actions);
        }
        if is_frequent {
            let label = if is_dir {
                "Remove from Quick access"
            } else {
                "Remove from Recent"
            };
            if Item::new(label).icon(Icon::UNPIN).clicked(ui, menu) {
                actions.push(AppAction::Unpin(path.to_path_buf()));
            }
        }
        if is_dir
            && Item::new("Paste")
                .icon(Icon::Paste)
                .enabled(can_paste)
                .clicked(ui, menu)
        {
            actions.push(AppAction::PasteInto(path.to_path_buf()));
        }
        separator(ui, &menu.colors);
        if Item::new("Copy as path")
            .icon(Icon::COPY_PATH)
            .clicked(ui, menu)
        {
            actions.push(AppAction::CopyPath(vec![path.to_path_buf()]));
        }
        if is_dir
            && Item::new("Open in Terminal")
                .icon(Icon::TERMINAL)
                .clicked(ui, menu)
        {
            actions.push(AppAction::OpenInTerminal(path.to_path_buf()));
        }
        if Item::new("Properties")
            .icon(Icon::PROPERTIES)
            .clicked(ui, menu)
        {
            actions.push(AppAction::ShowProperties(vec![path.to_path_buf()]));
        }
        separator(ui, &menu.colors);
        let paths = [path.to_path_buf()];
        let folder = parent.as_deref().unwrap_or(&tab.path);
        more_options(ui, menu, folder, &paths, pos, actions);
    });
}

fn tab_menu(
    popup: Popup<'_>,
    cx: &mut Cx,
    id: u64,
    tab_count: usize,
    actions: &mut Vec<AppAction>,
) {
    menu::show(popup, 230.0, cx.colors, cx.images, |ui, menu| {
        for (label, shortcut, enabled, action) in [
            ("New tab", "Ctrl+T", true, AppAction::NewTab),
            ("Duplicate tab", "", true, AppAction::DuplicateTab(id)),
        ] {
            if Item::new(label)
                .shortcut(shortcut)
                .enabled(enabled)
                .clicked(ui, menu)
            {
                actions.push(action);
            }
        }
        separator(ui, &menu.colors);
        let several = tab_count > 1;
        for (label, shortcut, enabled, action) in [
            ("Close tab", "Ctrl+W", true, AppAction::CloseTab(id)),
            (
                "Close other tabs",
                "",
                several,
                AppAction::CloseOtherTabs(id),
            ),
            (
                "Close tabs to the right",
                "",
                several,
                AppAction::CloseTabsToTheRight(id),
            ),
        ] {
            if Item::new(label)
                .shortcut(shortcut)
                .enabled(enabled)
                .clicked(ui, menu)
            {
                actions.push(action);
            }
        }
    });
}
