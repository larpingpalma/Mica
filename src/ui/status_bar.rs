use crate::app::events::AppAction;
use crate::app::state::TabState;
use crate::filesystem::metadata::ViewMode;
use crate::filesystem::places;
use crate::theme::fonts::regular;
use crate::theme::metrics::TEXT;
use crate::ui::Cx;
use crate::ui::icons::Icon;
use crate::ui::widgets::{describe_selected, divider_v, interact, text_in_rect};
use crate::windows::format::byte_size;
use egui::{Align, Color32, CornerRadius, Rect, Role, Sense, Ui, pos2, vec2};

pub fn show(ui: &Ui, cx: &mut Cx, tab: &TabState) {
    let bar = ui.max_rect();
    let colors = cx.colors;
    ui.painter()
        .rect_filled(bar, CornerRadius::ZERO, colors.status_bar_bg);

    let is_list = tab.search_query.is_some()
        || !(places::is_home(&tab.path) || places::is_this_pc(&tab.path));
    let count = if is_list {
        tab.entries.len()
    } else if places::is_this_pc(&tab.path) {
        cx.places.drives.len()
    } else {
        cx.places.quick.len()
    };
    let mut parts = vec![plural(count, "item")];
    if is_list && tab.selected_count > 0 {
        let mut selected = format!("{} selected", plural(tab.selected_count, "item"));
        // Explorer leaves out the size as soon as a folder is selected.
        if tab.selected_folders == 0 {
            selected.push_str(&format!("  {}", byte_size(tab.selected_bytes)));
        }
        parts.push(selected);
    }
    if is_list && tab.loading {
        parts.push("Working on it…".to_owned());
    }

    let mut x = bar.left() + 15.0;
    let right = bar.right() - 60.0;
    for part in parts {
        let area = Rect::from_min_max(pos2(x, bar.top()), pos2(right.max(x), bar.bottom()));
        let (used, _) = text_in_rect(
            ui.painter(),
            area,
            Align::Min,
            &part,
            regular(TEXT),
            colors.text,
        );
        x = used.right() + 10.0;
        divider_v(
            ui.painter(),
            x,
            bar.top() + 6.0..=bar.bottom() - 6.0,
            colors.divider,
        );
        x += 10.0;
    }

    for (index, mode, icon, label) in [
        (
            2.0,
            ViewMode::Details,
            Icon::StatusDetails,
            "Displays information about each item in the window.",
        ),
        (
            1.0,
            ViewMode::LargeIcons,
            Icon::StatusLarge,
            "Display items by using large thumbnails.",
        ),
    ] {
        let rect = Rect::from_min_size(
            pos2(bar.right() - 4.0 - index * 24.0, bar.top() + 1.0),
            vec2(24.0, 23.0),
        );
        let response = interact(ui, rect, label, Sense::click());
        let is_active = tab.view_mode == mode;
        describe_selected(&response, Role::Button, is_active, mode.label());
        let fill = if is_active {
            colors.selected
        } else {
            colors.button_fill(&response)
        };
        ui.painter().rect_filled(rect, 3, fill);
        let (panel, ink) = if colors.is_dark {
            (Color32::from_gray(0xC4), Color32::from_gray(0x18))
        } else {
            (Color32::from_gray(0x6A), Color32::from_gray(0xF4))
        };
        icon.paint_with(ui.painter(), rect, 14.0, panel, ink);
        if response.clicked() {
            cx.act(AppAction::SetViewMode(mode));
        }
        response.on_hover_text(label);
    }
}

pub fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}
