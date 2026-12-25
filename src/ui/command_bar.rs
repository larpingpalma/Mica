//! New, Cut, Copy, … Sort, View and the button for the details pane.

use crate::app::events::AppAction;
use crate::app::state::TabState;
use crate::config::settings::SidePaneMode;
use crate::filesystem::metadata::{SortColumn, ViewMode};
use crate::filesystem::places;
use crate::theme::ThemeMode;
use crate::theme::fonts::regular;
use crate::theme::metrics::TEXT;
use crate::ui::Cx;
use crate::ui::icons::{Icon, chevron};
use crate::ui::menu::{self, Item, Menu, separator};
use crate::ui::navigation::below;
use crate::ui::widgets::{
    describe, divider_h, divider_v, icon_button, interact, paint_button_fill, text_width,
};
use crate::windows::dwm::BackdropMode;
use crate::windows::shell_image::ImageSource;
use egui::{Align2, CornerRadius, Popup, Rect, Response, Role, Sense, Ui, pos2, vec2};

/// What the undo and redo entries of the menu say, if there is something to undo.
pub struct UndoLabels {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

pub fn view_icon(mode: ViewMode) -> Icon {
    match mode {
        ViewMode::ExtraLargeIcons => Icon::LayoutIcons(0),
        ViewMode::LargeIcons => Icon::LayoutIcons(1),
        ViewMode::MediumIcons => Icon::LayoutIcons(2),
        ViewMode::SmallIcons => Icon::LayoutSmall,
        ViewMode::List => Icon::LayoutList,
        ViewMode::Details => Icon::LayoutDetails,
        ViewMode::Tiles => Icon::LayoutTiles,
        ViewMode::Content => Icon::LayoutContent,
    }
}

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &TabState, undo: &UndoLabels) {
    let bar = ui.max_rect();
    let colors = cx.colors;
    ui.painter()
        .rect_filled(bar, CornerRadius::ZERO, colors.command_bar_bg);
    divider_h(
        ui.painter(),
        bar.x_range().into(),
        bar.bottom() - 1.0,
        colors.divider,
    );

    let is_folder = !places::is_virtual(&tab.path) && !places::is_network_server(&tab.path);
    let can_create = is_folder && tab.search_query.is_none();
    let has_selection = tab.selected_count > 0;

    let top = bar.top() + 8.0;
    let mut x = bar.left() + 8.0;

    // New
    let new_rect = Rect::from_min_size(pos2(x, top), vec2(84.0, 32.0));
    let new = labelled_button(ui, new_rect, Icon::New, "New", true, can_create, cx);
    if can_create {
        let popup = Popup::menu(&new).at_position(below(ui, new_rect));
        new_menu(popup, cx);
    }
    x = new_rect.right() + 12.0;
    divider_v(
        ui.painter(),
        x - 7.0,
        top + 4.0..=top + 28.0,
        colors.divider,
    );

    // Buttons that have no room are in the "…" menu instead.
    let details_width = 96.0;
    let fits = |x: f32, width: f32| x + width < bar.right() - details_width - 60.0;
    let commands = if tab.is_recycle_bin() {
        Vec::new()
    } else {
        vec![
            (Icon::Cut, "Cut (Ctrl+X)", has_selection, AppAction::Cut),
            (Icon::Copy, "Copy (Ctrl+C)", has_selection, AppAction::Copy),
            (
                Icon::Paste,
                "Paste (Ctrl+V)",
                is_folder && cx.clipboard_has_files,
                AppAction::Paste,
            ),
            (
                Icon::Rename,
                "Rename (F2)",
                has_selection,
                AppAction::StartRename,
            ),
            (Icon::Share, "Share", has_selection, AppAction::Share),
            (
                Icon::Delete,
                "Delete (Delete)",
                has_selection,
                AppAction::Delete { permanent: false },
            ),
        ]
    };
    let mut hidden = Vec::new();
    if tab.is_recycle_bin() {
        let any = !tab.entries.is_empty();
        let restore = if has_selection {
            "Restore selected items"
        } else {
            "Restore all items"
        };
        let delete = AppAction::Delete { permanent: true };
        for (icon, label, enabled, action) in [
            (
                Icon::RECYCLE_BIN,
                "Empty Recycle Bin",
                any,
                AppAction::EmptyRecycleBin,
            ),
            (Icon::UNDO, restore, any, AppAction::Restore(Vec::new())),
            (Icon::Delete, "Delete", has_selection, delete),
        ] {
            let width = text_width(ui.painter(), label, regular(TEXT)) + 46.0;
            // Only looked up when it is needed, because there may be thousands of items.
            let complete = |action| match action {
                AppAction::Restore(_) => AppAction::Restore(tab.items_to_restore()),
                action => action,
            };
            if !fits(x, width) {
                hidden.push((icon, label, enabled, action));
                continue;
            }
            let rect = Rect::from_min_size(pos2(x, top), vec2(width, 32.0));
            if labelled_button(ui, rect, icon, label, false, enabled, cx).clicked() {
                cx.act(complete(action));
            }
            x = rect.right() + 6.0;
        }
        x += 4.0;
    }
    for (icon, label, enabled, action) in commands {
        if !fits(x, 40.0) {
            hidden.push((icon, label, enabled, action));
            continue;
        }
        let rect = Rect::from_min_size(pos2(x, top), vec2(40.0, 32.0));
        if icon_button(ui, rect, icon, 15.0, enabled, label, &colors).clicked() {
            cx.act(action);
        }
        x += 48.0;
    }
    if fits(x, 8.0) {
        divider_v(
            ui.painter(),
            x - 2.0,
            top + 4.0..=top + 28.0,
            colors.divider,
        );
    }
    x += 5.0;

    let is_list =
        !places::is_virtual(&tab.path) || tab.is_recycle_bin() || tab.search_query.is_some();
    let sort_fits = fits(x, 82.0);
    if sort_fits {
        let rect = Rect::from_min_size(pos2(x, top), vec2(82.0, 32.0));
        let sort = labelled_button(ui, rect, Icon::Sort, "Sort", true, is_list, cx);
        if is_list {
            let popup = Popup::menu(&sort).at_position(below(ui, rect));
            let mut actions = Vec::new();
            menu::show(popup, 200.0, colors, cx.images, |ui, menu| {
                sort_items(ui, menu, tab, &mut actions);
            });
            cx.actions.append(&mut actions);
        }
        x = rect.right() + 6.0;
    }
    let view_fits = fits(x, 84.0);
    if view_fits {
        let rect = Rect::from_min_size(pos2(x, top), vec2(84.0, 32.0));
        let view = labelled_button(ui, rect, Icon::View, "View", true, true, cx);
        let popup = Popup::menu(&view).at_position(below(ui, rect));
        let mut actions = Vec::new();
        let flags = ViewFlags::new(cx);
        menu::show(popup, 260.0, colors, cx.images, |ui, menu| {
            view_items(ui, menu, tab, flags, &mut actions);
        });
        cx.actions.append(&mut actions);
        x = rect.right() + 5.0;
        divider_v(ui.painter(), x, top + 4.0..=top + 28.0, colors.divider);
        x += 5.0;
    }

    let more_rect = Rect::from_min_size(pos2(x, top), vec2(40.0, 32.0));
    let more = icon_button(ui, more_rect, Icon::MORE, 16.0, true, "See more", &colors);
    let popup = Popup::menu(&more).at_position(below(ui, more_rect));
    more_menu(popup, cx, tab, undo, &hidden, !sort_fits, !view_fits);

    // Details, on the right.
    let rect = Rect::from_min_size(
        pos2(bar.right() - details_width - 4.0, top),
        vec2(details_width - 4.0, 32.0),
    );
    if rect.left() > more_rect.right() {
        let is_open = cx.settings.side_pane_mode == SidePaneMode::Details;
        if is_open {
            ui.painter().rect_filled(rect, 4, colors.selected);
        }
        let details = labelled_button(ui, rect, Icon::DetailsPane, "Details", false, true, cx);
        if details.clicked() {
            cx.act(AppAction::ToggleSidePane(SidePaneMode::Details));
        }
    }
}

fn labelled_button(
    ui: &Ui,
    rect: Rect,
    icon: Icon,
    label: &str,
    has_menu: bool,
    enabled: bool,
    cx: &Cx,
) -> Response {
    let colors = &cx.colors;
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = interact(ui, rect, label, sense);
    describe(&response, Role::Button, enabled, label);
    if enabled {
        paint_button_fill(ui.painter(), rect, &response, colors);
    }
    let icon_rect = Rect::from_min_size(pos2(rect.left() + 9.0, rect.top()), vec2(18.0, 32.0));
    icon.paint(ui.painter(), icon_rect, 15.0, colors, enabled);
    let color = if enabled {
        colors.text
    } else {
        colors.text_disabled
    };
    let text_pos = pos2(rect.left() + 34.0, rect.center().y + 1.0);
    ui.painter()
        .text(text_pos, Align2::LEFT_CENTER, label, regular(TEXT), color);
    if has_menu {
        let x = text_pos.x + text_width(ui.painter(), label, regular(TEXT)) + 12.0;
        let color = if enabled {
            colors.text_secondary
        } else {
            colors.text_disabled
        };
        chevron(ui.painter(), pos2(x, text_pos.y), 8.0, true, color);
    }
    response
}

fn new_menu(popup: Popup<'_>, cx: &mut Cx) {
    let mut actions = Vec::new();
    let types = cx.places.new_types.clone();
    menu::show(popup, 260.0, cx.colors, cx.images, |ui, menu| {
        new_items(ui, menu, &types, &mut actions);
    });
    cx.actions.append(&mut actions);
}

/// Folder, and the file types that programs have registered for the "New" menu.
pub fn new_items(
    ui: &mut Ui,
    menu: &mut Menu,
    types: &[crate::windows::shell::NewItemType],
    actions: &mut Vec<AppAction>,
) {
    if Item::new("Folder")
        .image(Some(&ImageSource::Folder))
        .shortcut("Ctrl+Shift+N")
        .clicked(ui, menu)
    {
        actions.push(AppAction::NewFolder);
    }
    if Item::new("Shortcut")
        .image(Some(&ImageSource::Extension("lnk".into())))
        .clicked(ui, menu)
    {
        actions.push(AppAction::NewShortcut);
    }
    separator(ui, &menu.colors);
    for kind in types {
        let image = ImageSource::Extension(kind.extension.trim_start_matches('.').into());
        if Item::new(&kind.name).image(Some(&image)).clicked(ui, menu) {
            actions.push(AppAction::NewFile(kind.clone()));
        }
    }
}

pub fn sort_items(ui: &mut Ui, menu: &mut Menu, tab: &TabState, actions: &mut Vec<AppAction>) {
    menu.check_column = true;
    for &column in SortColumn::all_in(&tab.path) {
        if Item::new(column.label())
            .radio(tab.sort.column == column)
            .clicked(ui, menu)
        {
            actions.push(AppAction::SortBy(column));
        }
    }
    separator(ui, &menu.colors);
    for (label, ascending) in [("Ascending", true), ("Descending", false)] {
        if Item::new(label)
            .radio(tab.sort.ascending == ascending)
            .clicked(ui, menu)
        {
            actions.push(AppAction::SetSortAscending(ascending));
        }
    }
}

/// The settings that the "View" menu shows.
#[derive(Clone, Copy)]
pub struct ViewFlags {
    pane: SidePaneMode,
    compact: bool,
    hidden: bool,
    extensions: bool,
}

impl ViewFlags {
    pub fn new(cx: &Cx) -> Self {
        Self {
            pane: cx.settings.side_pane_mode,
            compact: cx.settings.compact_view,
            hidden: cx.settings.show_hidden,
            extensions: cx.settings.show_extensions,
        }
    }
}

pub fn view_items(
    ui: &mut Ui,
    menu: &mut Menu,
    tab: &TabState,
    flags: ViewFlags,
    actions: &mut Vec<AppAction>,
) {
    menu.check_column = true;
    for (index, mode) in ViewMode::ALL.into_iter().enumerate() {
        if Item::new(mode.label())
            .icon(view_icon(mode))
            .radio(tab.view_mode == mode)
            .shortcut(&format!("Ctrl+Shift+{}", index + 1))
            .clicked(ui, menu)
        {
            actions.push(AppAction::SetViewMode(mode));
        }
    }
    separator(ui, &menu.colors);
    for (label, icon, pane) in [
        ("Details pane", Icon::DetailsPane, SidePaneMode::Details),
        ("Preview pane", Icon::PreviewPane, SidePaneMode::Preview),
    ] {
        if Item::new(label)
            .icon(icon)
            .check(flags.pane == pane)
            .clicked(ui, menu)
        {
            actions.push(AppAction::ToggleSidePane(pane));
        }
    }
    separator(ui, &menu.colors);
    Item::new("Show").submenu(ui, menu, 220.0, |ui, menu| {
        menu.check_column = true;
        for (label, checked, action) in [
            ("Compact view", flags.compact, AppAction::ToggleCompact),
            (
                "File name extensions",
                flags.extensions,
                AppAction::ToggleExtensions,
            ),
            ("Hidden items", flags.hidden, AppAction::ToggleHidden),
        ] {
            if Item::new(label).check(checked).clicked(ui, menu) {
                actions.push(action);
            }
        }
    });
}

fn more_menu(
    popup: Popup<'_>,
    cx: &mut Cx,
    tab: &TabState,
    undo: &UndoLabels,
    hidden: &[(Icon, &str, bool, AppAction)],
    show_sort: bool,
    show_view: bool,
) {
    let mut actions = Vec::new();
    let flags = ViewFlags::new(cx);
    let theme = cx.settings.theme_mode;
    let backdrop = cx.settings.backdrop_mode;
    let mut properties = tab.selected_paths();
    if properties.is_empty() && !places::is_virtual(&tab.path) {
        properties.push(tab.path.clone());
    }
    menu::show(popup, 280.0, cx.colors, cx.images, |ui, menu| {
        for (icon, label, enabled, action) in hidden {
            let name = label.split(" (").next().unwrap_or(label);
            if Item::new(name)
                .icon(*icon)
                .enabled(*enabled)
                .clicked(ui, menu)
            {
                actions.push(match action {
                    AppAction::Restore(_) => AppAction::Restore(tab.items_to_restore()),
                    action => action.clone(),
                });
            }
        }
        if show_sort {
            Item::new("Sort")
                .icon(Icon::Sort)
                .submenu(ui, menu, 200.0, |ui, menu| {
                    sort_items(ui, menu, tab, &mut actions);
                });
        }
        if show_view {
            Item::new("View")
                .icon(Icon::View)
                .submenu(ui, menu, 260.0, |ui, menu| {
                    view_items(ui, menu, tab, flags, &mut actions);
                });
        }
        if !hidden.is_empty() || show_sort || show_view {
            separator(ui, &menu.colors);
        }

        for (icon, name, label, shortcut, action) in [
            (Icon::UNDO, "Undo", &undo.undo, "Ctrl+Z", AppAction::Undo),
            (Icon::REDO, "Redo", &undo.redo, "Ctrl+Y", AppAction::Redo),
        ] {
            let text = match label {
                Some(label) => format!("{name} {label}"),
                None => name.to_owned(),
            };
            if Item::new(&text)
                .icon(icon)
                .shortcut(shortcut)
                .enabled(label.is_some())
                .clicked(ui, menu)
            {
                actions.push(action);
            }
        }
        separator(ui, &menu.colors);
        let any = !tab.entries.is_empty();
        for (icon, label, shortcut, enabled, action) in [
            (
                Some(Icon::SELECT_ALL),
                "Select all",
                "Ctrl+A",
                any,
                AppAction::SelectAll,
            ),
            (
                None,
                "Select none",
                "",
                tab.selected_count > 0,
                AppAction::SelectNone,
            ),
            (
                None,
                "Invert selection",
                "",
                any,
                AppAction::InvertSelection,
            ),
        ] {
            let mut item = Item::new(label).shortcut(shortcut).enabled(enabled);
            item.icon = icon;
            if item.clicked(ui, menu) {
                actions.push(action);
            }
        }
        separator(ui, &menu.colors);
        if Item::new("Copy path")
            .icon(Icon::COPY_PATH)
            .shortcut("Ctrl+Shift+C")
            .enabled(!properties.is_empty() && !tab.is_recycle_bin())
            .clicked(ui, menu)
        {
            actions.push(AppAction::CopyPath(properties.clone()));
        }
        if Item::new("Open Recycle Bin")
            .icon(Icon::RECYCLE_BIN)
            .clicked(ui, menu)
        {
            actions.push(AppAction::Navigate(places::recycle_bin()));
        }
        if Item::new("Properties")
            .icon(Icon::PROPERTIES)
            .shortcut("Alt+Enter")
            .enabled(!properties.is_empty())
            .clicked(ui, menu)
        {
            actions.push(AppAction::ShowProperties(properties.clone()));
        }
        separator(ui, &menu.colors);
        Item::new("Theme")
            .icon(Icon::THEME)
            .submenu(ui, menu, 200.0, |ui, menu| {
                menu.check_column = true;
                for mode in ThemeMode::ALL {
                    if Item::new(mode.label())
                        .radio(theme == mode)
                        .clicked(ui, menu)
                    {
                        actions.push(AppAction::SetThemeMode(mode));
                    }
                }
            });
        Item::new("Window material").submenu(ui, menu, 200.0, |ui, menu| {
            menu.check_column = true;
            for mode in BackdropMode::ALL {
                if Item::new(mode.label())
                    .radio(backdrop == mode)
                    .clicked(ui, menu)
                {
                    actions.push(AppAction::SetBackdropMode(mode));
                }
            }
        });
    });
    cx.actions.append(&mut actions);
}
