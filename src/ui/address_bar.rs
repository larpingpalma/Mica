use crate::app::events::AppAction;
use crate::app::state::TabState;
use crate::filesystem::navigation::{BreadcrumbSegment, build_breadcrumbs, folder_display_name};
use crate::filesystem::places;
use crate::theme::fonts::regular;
use crate::theme::metrics::TEXT_ADDRESS;
use crate::theme::motion;
use crate::ui::Cx;
use crate::ui::icons::Icon;
use crate::ui::menu::{self, Item};
use crate::ui::navigation::{below, paint_field, select_all};
use crate::ui::widgets::{describe, interact, paint_button_fill, text_in_rect, text_width};
use crate::windows::shell_image::ImageSource;
use egui::{
    Align, Area, Color32, Key, Modifiers, Order, Popup, Rect, Response, Role, Sense, TextEdit, Ui,
    pos2, vec2,
};
use std::path::{Path, PathBuf};

const CHEVRON_WIDTH: f32 = 20.0;
const ICON_WIDTH: f32 = 36.0;
const MORE_WIDTH: f32 = 30.0;
const MAX_CRUMB_WIDTH: f32 = 240.0;
/// Space around the name of a folder, between two arrows.
const CRUMB_LEFT: f32 = 18.0;
const CRUMB_RIGHT: f32 = 4.0;

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState, rect: Rect) {
    if tab.address.is_some() {
        show_editor(ui, cx, tab, rect);
    } else {
        show_breadcrumbs(ui, cx, tab, rect);
    }
}

fn show_breadcrumbs(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState, rect: Rect) {
    let colors = cx.colors;
    let background = interact(ui, rect, "address", Sense::click());
    describe(&background, Role::Button, true, "Address bar");
    paint_field(ui, rect, "address-field", false, background.hovered(), cx);
    let mut edit = background.clicked();

    let painter = ui.painter().with_clip_rect(rect);
    let height = rect.shrink2(vec2(0.0, 3.0)).y_range();
    let mut x = rect.left() + 3.0;

    let mut crumbs = build_breadcrumbs(&tab.path);
    if let Some(query) = &tab.search_query {
        crumbs.push(BreadcrumbSegment {
            label: format!("Search results for \"{query}\""),
            path: tab.path.clone(),
        });
    }
    // Everything on this computer starts at a small monitor instead of the words "This PC".
    let root = (crumbs.len() > 1 && places::is_this_pc(&crumbs[0].path)).then(|| crumbs.remove(0));
    let icon = if places::is_home(&tab.path) {
        Icon::HOME
    } else if root.is_some() || places::is_this_pc(&tab.path) {
        Icon::THIS_PC
    } else if tab.is_recycle_bin() {
        Icon::RECYCLE_BIN
    } else {
        Icon::NETWORK
    };
    let icon_area = Rect::from_x_y_ranges(x..=x + ICON_WIDTH, height);
    let icon_button = interact(ui, icon_area, "address-icon", Sense::click());
    let label = if root.is_some() {
        "This PC"
    } else {
        "Edit address"
    };
    describe(&icon_button, Role::Button, true, label);
    paint_button_fill(&painter, icon_area, &icon_button, &colors);
    icon.paint(&painter, icon_area, 16.0, &colors, true);
    if icon_button.clicked() {
        match &root {
            Some(root) => cx.act(AppAction::Navigate(root.path.clone())),
            None => edit = true,
        }
    }
    x += ICON_WIDTH + 2.0;
    chevron(
        ui,
        cx,
        &painter,
        &mut x,
        height,
        root.as_ref().map(|r| r.path.as_path()),
    );

    let is_search = tab.search_query.is_some();
    let font = regular(TEXT_ADDRESS);
    let widths: Vec<f32> = crumbs
        .iter()
        .map(|c| {
            let text = text_width(&painter, &c.label, font.clone()).ceil() + 1.0;
            (text + CRUMB_LEFT + CRUMB_RIGHT).min(MAX_CRUMB_WIDTH)
        })
        .collect();

    // Leave out folders from the left until the rest fits.
    let available = rect.right() - x - MORE_WIDTH;
    let total = |from: usize| {
        widths[from..].iter().sum::<f32>() + (widths.len() - from) as f32 * CHEVRON_WIDTH
    };
    let mut first = 0;
    while first + 1 < crumbs.len() && total(first) > available {
        first += 1;
    }

    // "…" lists the folders that were left out.
    if first > 0 {
        let area = Rect::from_x_y_ranges(x + 4.0..=x + MORE_WIDTH + 4.0, height);
        let more = interact(ui, area, "address-overflow", Sense::click());
        describe(&more, Role::Button, true, "Show hidden folders");
        paint_button_fill(&painter, area, &more, &colors);
        Icon::MORE.paint(&painter, area, 14.0, &colors, true);
        let popup = Popup::menu(&more).at_position(below(ui, area));
        let mut target = None;
        menu::show(popup, 260.0, colors, cx.images, |ui, menu| {
            for crumb in crumbs[..first].iter().rev() {
                if Item::new(&crumb.label).icon(Icon::FOLDER).clicked(ui, menu) {
                    target = Some(crumb.path.clone());
                }
            }
        });
        if let Some(path) = target {
            cx.act(AppAction::Navigate(path));
        }
        x += MORE_WIDTH - 5.0;
    }

    for (index, crumb) in crumbs.iter().enumerate().skip(first) {
        let is_last = index + 1 == crumbs.len();
        let area = Rect::from_x_y_ranges(x..=(x + widths[index]).min(rect.right() - 4.0), height);
        let response = interact(ui, area, ("crumb", index), Sense::click());
        describe(&response, Role::Button, true, &crumb.label);
        let pill = Rect::from_min_max(pos2(area.left() + CRUMB_LEFT / 2.0, area.top()), area.max);
        paint_button_fill(&painter, pill, &response, &colors);
        let is_target = cx.is_drop_target(&crumb.path) && !is_last;
        if is_target {
            painter.rect_filled(pill, 4, colors.selected);
        }
        text_in_rect(
            &painter,
            Rect::from_min_max(
                pos2(area.left() + CRUMB_LEFT, area.top() - 2.0),
                pos2(area.right() - CRUMB_RIGHT, area.bottom() - 2.0),
            ),
            Align::Min,
            &crumb.label,
            font.clone(),
            colors.text,
        );
        if !(is_search && is_last) {
            if response.clicked() {
                cx.act(AppAction::Navigate(crumb.path.clone()));
            } else if response.middle_clicked() {
                cx.act(AppAction::OpenInNewTab(crumb.path.clone()));
            }
            if !places::is_virtual(&crumb.path) {
                cx.drops.add(area, &crumb.path, &crumb.label);
            }
        }
        x = area.right();
        if !(is_search && is_last) {
            chevron(ui, cx, &painter, &mut x, height, Some(&crumb.path));
        }
    }

    if edit {
        tab.start_address_edit();
    }
}

/// The arrow after a folder, which lists the folders inside. Without a folder it lists the
/// places everything starts from.
fn chevron(
    ui: &mut Ui,
    cx: &mut Cx,
    painter: &egui::Painter,
    x: &mut f32,
    height: egui::Rangef,
    parent: Option<&Path>,
) {
    let area = Rect::from_x_y_ranges(*x..=*x + CHEVRON_WIDTH, height);
    *x += CHEVRON_WIDTH;
    let response = interact(ui, area, ("chevron", parent), Sense::click());
    let label = match parent {
        Some(path) => format!("Folders in {}", folder_display_name(path)),
        None => "Locations".to_owned(),
    };
    describe(&response, Role::Button, true, &label);
    let popup = Popup::menu(&response).at_position(below(ui, area));
    let is_open = popup.is_open();
    paint_button_fill(painter, area, &response, &cx.colors);
    let turn = motion::openness(ui.ctx(), response.id, is_open);
    crate::ui::icons::chevron(painter, area.center(), 10.0, turn, cx.colors.text);
    if !is_open {
        return;
    }

    let folders = match parent {
        None => Some(vec![
            places::home(),
            places::this_pc(),
            places::network(),
            places::recycle_bin(),
        ]),
        Some(path) if places::is_home(path) => Some(
            cx.places
                .quick
                .iter()
                .filter(|q| q.is_dir)
                .map(|q| q.path.clone())
                .collect(),
        ),
        Some(path) if places::is_this_pc(path) => {
            Some(cx.places.drives.iter().map(|d| d.path.clone()).collect())
        }
        Some(path) => cx.subfolders(path),
    };
    let images: Vec<ImageSource> = folders
        .iter()
        .flatten()
        .map(|folder| cx.place_image(folder))
        .collect();
    let mut target: Option<PathBuf> = None;
    let colors = cx.colors;
    menu::show(popup, 280.0, colors, cx.images, |ui, menu| match &folders {
        None => _ = Item::new("Loading…").enabled(false).show(ui, menu),
        Some(folders) if folders.is_empty() => {
            Item::new("No folders").enabled(false).show(ui, menu);
        }
        Some(folders) => {
            for (index, folder) in folders.iter().enumerate() {
                let image = &images[index];
                if Item::new(&folder_display_name(folder))
                    .image(Some(image))
                    .clicked(ui, menu)
                {
                    target = Some(folder.clone());
                }
            }
        }
    });
    if let Some(path) = target {
        cx.act(AppAction::Navigate(path));
    }
}

fn show_editor(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState, rect: Rect) {
    let Some(editor) = &mut tab.address else {
        return;
    };
    paint_field(ui, rect, "address-field", true, true, cx);

    // Take the arrow keys before the text field uses them to move the cursor.
    let count = editor.suggestions.len();
    if count > 0 {
        let (down, up) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
            )
        });
        if down || up {
            editor.highlighted = match (editor.highlighted, down) {
                (None, true) => Some(0),
                (None, false) => Some(count - 1),
                (Some(i), true) => Some((i + 1) % count),
                (Some(i), false) => Some((i + count - 1) % count),
            };
            if let Some(path) = editor.highlighted.and_then(|i| editor.suggestions.get(i)) {
                editor.text = path.display().to_string();
                editor.suggested_for = editor.text.clone();
                let end = editor.text.chars().count();
                crate::ui::navigation::select_range(ui, editor_id(ui, tab.id), end, end);
            }
        }
    }

    let id = editor_id(ui, tab.id);
    let field = Rect::from_min_max(
        pos2(rect.left() + 12.0, rect.top() + 1.0),
        pos2(rect.right() - 8.0, rect.bottom() - 2.0),
    );
    let edit = TextEdit::singleline(&mut editor.text)
        .id(id)
        .font(regular(TEXT_ADDRESS))
        .frame(egui::Frame::NONE)
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO)
        .desired_width(field.width());
    let response = ui.put(field, edit);
    if std::mem::take(&mut editor.start) {
        response.request_focus();
        select_all(ui, id, &editor.text);
        editor.suggested_for = editor.text.clone();
        return;
    }
    if response.changed() {
        editor.error = None;
        editor.highlighted = None;
        if editor.text != editor.suggested_for {
            editor.suggested_for = editor.text.clone();
            cx.workers.suggest(editor.text.clone());
        }
    }

    let chosen = show_suggestions(
        ui,
        cx,
        &editor.suggestions,
        editor.highlighted,
        rect,
        &response,
    );
    if let Some(path) = chosen {
        cx.act(AppAction::Navigate(path));
        tab.address = None;
        return;
    }
    if response.lost_focus() {
        let (enter, escape, press) = ui.input(|i| {
            (
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Escape),
                i.pointer.press_origin(),
            )
        });
        let in_suggestions = press
            .zip(cx.state.suggestions_rect)
            .is_some_and(|(pos, area)| area.contains(pos));
        if enter {
            cx.act(AppAction::SubmitAddress(editor.text.clone()));
            tab.address = None;
        } else if in_suggestions && !escape {
            response.request_focus();
        } else {
            tab.address = None;
        }
    }
}

fn editor_id(ui: &Ui, tab: u64) -> egui::Id {
    ui.scope_id().with(("address-editor", tab))
}

/// Folders that complete the typed path.
fn show_suggestions(
    ui: &Ui,
    cx: &mut Cx,
    folders: &[PathBuf],
    highlighted: Option<usize>,
    anchor: Rect,
    field: &Response,
) -> Option<PathBuf> {
    cx.state.suggestions_rect = None;
    if folders.is_empty() || !field.has_focus() && !field.lost_focus() {
        return None;
    }
    let colors = cx.colors;
    let mut chosen = None;
    let area = Area::new(field.id.with("suggestions"))
        .order(Order::Foreground)
        .fixed_pos(anchor.left_bottom() + vec2(0.0, 2.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(anchor.width() - 10.0);
                for (index, folder) in folders.iter().enumerate() {
                    let size = vec2(ui.available_width(), 28.0);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                    let text = folder.display().to_string();
                    describe(&response, Role::Button, true, &text);
                    let fill = if highlighted == Some(index) {
                        colors.selected
                    } else if response.hovered() {
                        colors.menu_hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, 4, fill);
                    let area = rect.shrink2(vec2(8.0, 0.0));
                    text_in_rect(
                        ui.painter(),
                        area,
                        Align::Min,
                        &text,
                        regular(crate::theme::metrics::TEXT),
                        colors.text,
                    );
                    if response.clicked() {
                        chosen = Some(folder.clone());
                    }
                }
            });
        });
    cx.state.suggestions_rect = Some(area.response.rect);
    chosen
}
