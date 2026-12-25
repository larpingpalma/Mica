//! The Details layout: a row per file, with resizable columns.

use crate::app::events::AppAction;
use crate::app::state::TabState;
use crate::config::settings::AppSettings;
use crate::filesystem::metadata::{FileEntry, SortColumn};
use crate::filesystem::places;
use crate::theme::fonts::regular;
use crate::theme::metrics::{CONTROL_RADIUS, TEXT};
use crate::ui::Cx;
use crate::ui::file_view::{ItemParts, ItemState, MARGIN};
use crate::ui::icons::Icon;
use crate::ui::menu::{self, Item};
use crate::ui::widgets::{describe, divider_v, interact, text_in_rect, text_width};
use egui::{
    Align, Color32, CursorIcon, Painter, Popup, Rect, Role, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};
use std::path::Path;

const PADDING: f32 = 8.0;
const FOLDER_WIDTH: f32 = 280.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    /// `None` is the folder an item was found in, which is only shown while searching.
    pub kind: Option<SortColumn>,
    pub left: f32,
    pub width: f32,
}

impl Column {
    fn label(self) -> &'static str {
        self.kind.map_or("Folder", SortColumn::label)
    }

    fn is_right_aligned(self) -> bool {
        self.kind == Some(SortColumn::Size)
    }
}

pub fn columns(settings: &AppSettings, folder: &Path, searching: bool) -> Vec<Column> {
    let visible = SortColumn::all_in(folder)
        .iter()
        .copied()
        .filter(|c| settings.column_visibility.is_visible(*c))
        .map(|c| (Some(c), settings.column_widths.get(c)));
    let folder = (searching && !places::is_recycle_bin(folder)).then_some((None, FOLDER_WIDTH));
    let mut left = 0.0;
    visible
        .chain(folder)
        .map(|(kind, width)| {
            let column = Column { kind, left, width };
            left += width;
            column
        })
        .collect()
}

pub fn total_width(columns: &[Column]) -> f32 {
    columns.last().map_or(0.0, |c| c.left + c.width)
}

pub fn header(ui: &Ui, cx: &mut Cx, tab: &TabState, columns: &[Column], rect: Rect, scroll_x: f32) {
    let colors = cx.colors;
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let left = rect.left() + MARGIN - scroll_x;

    let background = interact(ui, rect, "header", Sense::click());
    column_menu(&background, cx, tab, None, ui);
    for column in columns {
        let cell = Rect::from_min_size(
            pos2(left + column.left, rect.top()),
            vec2(column.width, rect.height()),
        );
        if !cell.intersects(rect) {
            continue;
        }
        let response = interact(
            ui,
            cell.intersect(rect),
            ("header", column.label()),
            Sense::click(),
        );
        describe(&response, Role::Button, true, column.label());
        if column.kind.is_some() {
            painter.rect_filled(cell, 0, colors.button_fill(&response));
        }
        // The first header starts above the text of the names, not above their icons.
        let indent = if column.left == 0.0 {
            2.0 * PADDING
        } else {
            PADDING
        };
        text_in_rect(
            &painter,
            Rect::from_min_max(
                pos2(cell.left() + indent, cell.top() - 1.0),
                pos2(cell.right() - PADDING, cell.bottom() - 1.0),
            ),
            Align::Min,
            column.label(),
            regular(TEXT),
            colors.text_secondary,
        );
        if let Some(kind) = column.kind {
            if tab.sort.column == kind {
                let icon = if tab.sort.ascending {
                    Icon::CHEVRON_UP
                } else {
                    Icon::CHEVRON_DOWN
                };
                let area =
                    Rect::from_center_size(pos2(cell.center().x, rect.top() + 3.0), vec2(8.0, 8.0));
                icon.paint_with(
                    &painter,
                    area,
                    7.0,
                    colors.text_secondary,
                    colors.text_secondary,
                );
            }
            if response.clicked() {
                cx.act(AppAction::SortBy(kind));
            }
        }
        column_menu(&response, cx, tab, column.kind, ui);

        divider_v(
            &painter,
            cell.right(),
            rect.top()..=rect.bottom(),
            colors.divider,
        );
    }

    // The edges come last so they lie above both neighbours.
    for column in columns {
        let Some(kind) = column.kind else {
            continue;
        };
        let x = left + column.left + column.width;
        let edge = Rect::from_x_y_ranges(x - 4.0..=x + 4.0, rect.y_range()).intersect(rect);
        if !edge.is_positive() {
            continue;
        }
        let response = interact(ui, edge, ("edge", kind.label()), Sense::CLICK | Sense::DRAG);
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if response.double_clicked() {
            fit_column(ui, cx.settings, tab, kind);
        } else if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let width = (pointer.x - left - column.left).round();
            cx.settings.column_widths.set(kind, width);
        }
    }
}

/// Make a column just wide enough for its contents.
fn fit_column(ui: &Ui, settings: &mut AppSettings, tab: &TabState, column: SortColumn) {
    let extensions = settings.show_extensions;
    let mut texts: Vec<&str> = tab
        .entries
        .iter()
        .map(|e| cell_text(e, column, extensions))
        .collect();
    texts.sort_unstable_by_key(|t| std::cmp::Reverse(t.len()));
    texts.dedup();
    texts.truncate(40);
    texts.push(column.label());
    let widest = texts
        .iter()
        .map(|t| text_width(ui.painter(), t, regular(TEXT)))
        .fold(0.0, f32::max);
    let icon = if column == SortColumn::Name {
        19.0
    } else {
        0.0
    };
    let width = (widest + icon + 2.0 * PADDING + 2.0).ceil();
    settings.column_widths.set(column, width);
}

fn column_menu(
    response: &egui::Response,
    cx: &mut Cx,
    tab: &TabState,
    column: Option<SortColumn>,
    ui: &Ui,
) {
    let popup = Popup::context_menu(response);
    if !popup.is_open() {
        return;
    }
    let mut actions = Vec::new();
    let mut fit = Vec::new();
    let visibility = cx.settings.column_visibility.clone();
    menu::show(popup, 230.0, cx.colors, cx.images, |ui, menu| {
        menu.check_column = true;
        if let Some(column) = column
            && Item::new("Size Column to Fit").clicked(ui, menu)
        {
            fit.push(column);
        }
        if Item::new("Size All Columns to Fit").clicked(ui, menu) {
            let all = SortColumn::all_in(&tab.path).iter().copied();
            fit.extend(all.filter(|c| visibility.is_visible(*c)));
        }
        menu::separator(ui, &menu.colors);
        for &column in SortColumn::all_in(&tab.path) {
            let item = Item::new(column.label())
                .check(visibility.is_visible(column))
                .enabled(SortColumn::ALL[1..].contains(&column));
            if item.clicked(ui, menu) {
                actions.push(AppAction::ToggleColumn(column));
            }
        }
    });
    for column in fit {
        fit_column(ui, cx.settings, tab, column);
    }
    cx.actions.append(&mut actions);
}

fn cell_text(entry: &FileEntry, column: SortColumn, extensions: bool) -> &str {
    match column {
        SortColumn::Name => entry.display_name(extensions),
        SortColumn::DateModified => &entry.modified_str,
        SortColumn::Type => &entry.file_type,
        SortColumn::Size => &entry.size_str,
        SortColumn::DateCreated => &entry.created_str,
        SortColumn::OriginalLocation => entry.recycled.as_ref().map_or("", |r| &r.folder),
        SortColumn::DateDeleted => entry.recycled.as_ref().map_or("", |r| &r.deleted_str),
    }
}

pub fn paint_row(
    ui: &Ui,
    cx: &mut Cx,
    entry: &FileEntry,
    state: ItemState,
    rect: Rect,
    columns: &[Column],
    _sorted_by: SortColumn,
) -> ItemParts {
    let colors = cx.colors;
    let painter = ui.painter();
    let inset = if cx.settings.compact_view { 0.0 } else { 2.0 };
    let pill = rect.shrink2(vec2(0.0, inset));
    paint_highlight(painter, pill, state, cx);

    let mut parts = ItemParts {
        grip: Rect::NOTHING,
        name: Rect::NOTHING,
        elided: false,
    };
    for column in columns {
        let cell = Rect::from_min_size(
            pos2(rect.left() + column.left, rect.top()),
            vec2(column.width, rect.height()),
        );
        if column.kind == Some(SortColumn::Name) {
            let icon = Rect::from_min_size(
                pos2(cell.left() + 4.0, cell.center().y - 8.0),
                vec2(16.0, 16.0),
            );
            cx.images
                .paint_entry(painter, icon, entry, false, state.dimmed);
            let area = Rect::from_min_max(
                pos2(cell.left() + 24.0, cell.top()),
                pos2(cell.right() - PADDING, cell.bottom()),
            );
            parts.name = area;
            if !state.renaming {
                let color = if state.dimmed {
                    colors.text_secondary
                } else {
                    colors.text
                };
                let name = entry.display_name(cx.settings.show_extensions);
                let (used, elided) =
                    text_in_rect(painter, area, Align::Min, name, regular(TEXT), color);
                parts.name = Rect::from_x_y_ranges(used.x_range(), rect.y_range());
                parts.elided = elided;
            }
            parts.grip =
                Rect::from_x_y_ranges(cell.left()..=parts.name.right() + 2.0, rect.y_range());
            continue;
        }
        let align = if column.is_right_aligned() {
            Align::Max
        } else {
            Align::Min
        };
        let folder;
        let text = match column.kind {
            Some(kind) => cell_text(entry, kind, true),
            None => {
                folder = entry
                    .path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                &folder
            }
        };
        text_in_rect(
            painter,
            cell.shrink2(vec2(PADDING, 0.0)),
            align,
            text,
            regular(TEXT),
            colors.text_secondary,
        );
    }
    parts
}

/// The background of an item that is selected, hovered or about to receive files.
pub fn paint_highlight(painter: &Painter, rect: Rect, state: ItemState, cx: &Cx) {
    let colors = &cx.colors;
    let fill = match (state.selected || state.drop_target, state.hovered) {
        (true, true) => colors.selected_hover,
        (true, false) => colors.selected,
        (false, true) => colors.hover,
        (false, false) => Color32::TRANSPARENT,
    };
    painter.rect_filled(rect, CONTROL_RADIUS, fill);
    let border = if state.drop_target {
        Some(colors.accent)
    } else if state.focused {
        Some(colors.text.gamma_multiply(0.6))
    } else {
        None
    };
    if let Some(color) = border {
        painter.rect_stroke(
            rect,
            CONTROL_RADIUS,
            Stroke::new(1.0, color),
            StrokeKind::Inside,
        );
    }
}
