//! The bar with the arrows, the address bar and the search box.

use crate::app::events::AppAction;
use crate::app::state::{HistoryEntry, TabState};
use crate::filesystem::navigation::{folder_display_name, parent_directory};
use crate::theme::fonts::regular;
use crate::theme::metrics::{CONTROL_RADIUS, TEXT_ADDRESS};
use crate::theme::motion;
use crate::ui::Cx;
use crate::ui::address_bar;
use crate::ui::icons::Icon;
use crate::ui::menu::{self, Item};
use crate::ui::widgets::{icon_button, snap};
use egui::{CornerRadius, Key, Popup, Rect, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use std::time::{Duration, Instant};

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState) {
    let bar = ui.max_rect();
    let colors = cx.colors;
    ui.painter()
        .rect_filled(bar, CornerRadius::ZERO, colors.nav_bg);

    let is_wide = bar.width() > 760.0;
    let pitch = if is_wide { 48.0 } else { 38.0 };
    let button = |index: usize| {
        Rect::from_min_size(
            pos2(bar.left() + 12.0 + index as f32 * pitch, bar.top() + 8.0),
            vec2(32.0, 32.0),
        )
    };

    let back = icon_button(
        ui,
        button(0),
        Icon::BACK,
        14.0,
        !tab.back.is_empty(),
        "Back",
        &colors,
    );
    if back.clicked() {
        cx.act(AppAction::GoBack(1));
    }
    if let Some(steps) = history_menu(&back, cx, &tab.back) {
        cx.act(AppAction::GoBack(steps));
    }
    let forward = icon_button(
        ui,
        button(1),
        Icon::FORWARD,
        14.0,
        !tab.forward.is_empty(),
        "Forward",
        &colors,
    );
    if forward.clicked() {
        cx.act(AppAction::GoForward(1));
    }
    if let Some(steps) = history_menu(&forward, cx, &tab.forward) {
        cx.act(AppAction::GoForward(steps));
    }

    let parent = parent_directory(&tab.path);
    let up_label = match &parent {
        Some(parent) => format!("Up to \"{}\"", folder_display_name(parent)),
        None => "Up".to_owned(),
    };
    if icon_button(
        ui,
        button(2),
        Icon::UP,
        14.0,
        parent.is_some(),
        &up_label,
        &colors,
    )
    .clicked()
    {
        cx.act(AppAction::GoUp);
    }

    // Loading usually takes a blink. Only offer to stop it once it takes longer.
    let patience = Duration::from_millis(600);
    let is_slow = tab.loading && tab.loading_since.elapsed() > patience;
    if tab.loading && !is_slow {
        ui.ctx().request_repaint_after(patience);
    }
    if is_slow {
        if icon_button(ui, button(3), Icon::STOP, 14.0, true, "Stop", &colors).clicked() {
            tab.stop_loading();
        }
    } else {
        let label = format!("Refresh \"{}\"", tab.folder_name());
        if icon_button(ui, button(3), Icon::REFRESH, 14.0, true, &label, &colors).clicked() {
            cx.act(AppAction::Refresh);
        }
    }

    let search_width = (bar.width() * 0.22).clamp(130.0, 320.0).round();
    let search_rect = Rect::from_min_size(
        pos2(bar.right() - 12.0 - search_width, bar.top() + 8.0),
        vec2(search_width, 32.0),
    );
    let address_rect = Rect::from_min_max(
        pos2(button(3).right() + 14.0, bar.top() + 8.0),
        pos2(search_rect.left() - 8.0, bar.top() + 40.0),
    );
    address_bar::show(ui, cx, tab, address_rect);
    show_search(ui, cx, tab, search_rect);
}

/// Right-clicking an arrow lists the places it leads to. Returns the number of steps.
fn history_menu(response: &egui::Response, cx: &mut Cx, history: &[HistoryEntry]) -> Option<usize> {
    let mut chosen = None;
    let popup = Popup::context_menu(response);
    let popup = popup.at_position(response.rect.left_bottom() + vec2(0.0, 4.0));
    menu::show(popup, 260.0, cx.colors, cx.images, |ui, menu| {
        for (index, place) in history.iter().rev().take(12).enumerate() {
            let name = folder_display_name(&place.path);
            if Item::new(&name).icon(Icon::FOLDER).clicked(ui, menu) {
                chosen = Some(index + 1);
            }
        }
    });
    chosen
}

/// The field behind the address or the search text.
pub fn paint_field(ui: &Ui, rect: Rect, label: &str, focused: bool, hovered: bool, cx: &Cx) {
    let colors = &cx.colors;
    let fill = if focused {
        colors.input_focus_bg
    } else {
        let hover = motion::hover(ui.ctx(), ui.scope_id().with(label), hovered);
        motion::mix(colors.input_bg, colors.input_hover_bg, hover)
    };
    ui.painter().rect(
        rect,
        CONTROL_RADIUS,
        fill,
        Stroke::new(1.0, colors.input_border),
        StrokeKind::Inside,
    );
    if focused {
        // The accent line along the bottom, following the rounded corners.
        let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max);
        ui.painter()
            .with_clip_rect(line)
            .rect_filled(rect, CONTROL_RADIUS, colors.accent);
    }
}

fn show_search(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState, rect: Rect) {
    let colors = cx.colors;
    let id = ui.scope_id().with(("search", tab.id));
    let has_focus = ui.memory(|m| m.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    paint_field(ui, rect, "search-field", has_focus, hovered, cx);

    let icon_rect = Rect::from_min_max(pos2(rect.right() - 35.0, rect.top()), rect.max);
    let mut text_right = icon_rect.left();
    if !tab.search_text.is_empty() {
        let clear = Rect::from_min_size(
            pos2(icon_rect.left() - 24.0, rect.top() + 4.0),
            vec2(28.0, 24.0),
        );
        text_right = clear.left();
        if icon_button(ui, clear, Icon::CLOSE, 9.0, true, "Clear search", &colors).clicked() {
            cx.act(AppAction::SetSearch(String::new()));
        }
    }
    Icon::SEARCH.paint(ui.painter(), icon_rect, 13.0, &colors, true);

    let mut text = tab.search_text.clone();
    let field = Rect::from_min_max(
        pos2(rect.left() + 14.0, rect.top() + 1.0),
        pos2(text_right, rect.bottom() - 2.0),
    );
    let hint = egui::RichText::new(format!("Search {}", tab.folder_name()))
        .font(regular(TEXT_ADDRESS))
        .color(colors.text_secondary);
    let edit = TextEdit::singleline(&mut text)
        .id(id)
        .font(regular(TEXT_ADDRESS))
        .hint_text(hint)
        .frame(egui::Frame::NONE)
        .align(egui::Align2::LEFT_CENTER)
        .margin(egui::Margin::ZERO)
        .desired_width(field.width());
    let response = ui.put(field, edit);

    if std::mem::take(&mut tab.search_focus) {
        response.request_focus();
        select_all(ui, id, &text);
    }
    if text != tab.search_text {
        tab.search_text = text;
        tab.search_changed = Some(Instant::now());
    }
    if response.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            cx.act(AppAction::SetSearch(String::new()));
        } else if ui.input(|i| i.key_pressed(Key::Enter)) {
            cx.act(AppAction::SetSearch(tab.search_text.clone()));
        }
    }
}

pub fn select_all(ui: &Ui, id: egui::Id, text: &str) {
    select_range(ui, id, 0, text.chars().count());
}

/// Select characters of a text field that is about to get the focus.
pub fn select_range(ui: &Ui, id: egui::Id, from: usize, to: usize) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(from),
        CCursor::new(to),
    )));
    TextEdit::store_state(ui.ctx(), id, state);
}

/// A point below a control, for menus that open under it.
pub fn below(ui: &Ui, rect: Rect) -> egui::Pos2 {
    snap(ui.painter(), rect.left_bottom() + vec2(0.0, 4.0))
}
