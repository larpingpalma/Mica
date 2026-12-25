//! Icons of all sizes, List, Tiles and Content.

use crate::filesystem::metadata::{FileEntry, ViewMode};
use crate::theme::fonts::regular;
use crate::theme::metrics::TEXT;
use crate::ui::Cx;
use crate::ui::details_view::paint_highlight;
use crate::ui::file_view::{ItemParts, ItemState};
use crate::ui::widgets::{divider_h, elide, snap, text_in_rect};
use egui::{Align, Rect, Ui, Vec2, pos2, vec2};

pub fn cell_size(mode: ViewMode, compact: bool) -> Vec2 {
    let gap = if compact { 0.0 } else { 4.0 };
    match mode {
        ViewMode::ExtraLargeIcons => vec2(272.0 + gap, 312.0 + gap),
        ViewMode::LargeIcons => vec2(112.0 + gap, 146.0 + gap),
        ViewMode::MediumIcons => vec2(84.0 + gap, 96.0 + gap),
        ViewMode::Tiles => vec2(256.0 + gap, 58.0 + gap),
        _ => vec2(232.0, 24.0 + gap),
    }
}

fn icon_size(mode: ViewMode) -> f32 {
    match mode {
        ViewMode::ExtraLargeIcons => 256.0,
        ViewMode::LargeIcons => 96.0,
        ViewMode::MediumIcons | ViewMode::Tiles => 48.0,
        ViewMode::Content => 32.0,
        _ => 16.0,
    }
}

pub fn paint_item(
    ui: &Ui,
    cx: &mut Cx,
    entry: &FileEntry,
    state: ItemState,
    cell: Rect,
    mode: ViewMode,
) -> ItemParts {
    match mode {
        ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::MediumIcons => {
            paint_icon_above(ui, cx, entry, state, cell, icon_size(mode))
        }
        ViewMode::Tiles => paint_tile(ui, cx, entry, state, cell),
        ViewMode::Content => paint_content(ui, cx, entry, state, cell),
        _ => paint_small(ui, cx, entry, state, cell),
    }
}

fn paint_icon_above(
    ui: &Ui,
    cx: &mut Cx,
    entry: &FileEntry,
    state: ItemState,
    cell: Rect,
    size: f32,
) -> ItemParts {
    let colors = cx.colors;
    let painter = ui.painter();
    let frame = cell.shrink(2.0);
    paint_highlight(painter, frame, state, cx);

    let icon = Rect::from_min_size(
        pos2(cell.center().x - size / 2.0, frame.top() + 6.0),
        vec2(size, size),
    );
    cx.images
        .paint_entry(painter, icon, entry, true, state.dimmed);

    let area = Rect::from_min_max(
        pos2(frame.left() + 4.0, icon.bottom() + 4.0),
        pos2(frame.right() - 4.0, frame.bottom()),
    );
    let mut parts = ItemParts {
        grip: icon.union(area),
        name: area,
        elided: false,
    };
    if !state.renaming {
        let color = if state.dimmed {
            colors.text_secondary
        } else {
            colors.text
        };
        let name = entry.display_name(cx.settings.show_extensions);
        let galley = elide(painter, name, regular(TEXT), color, area.width(), 2, true);
        parts.elided = galley.elided;
        let used = Rect::from_center_size(
            pos2(area.center().x, area.top() + galley.size().y / 2.0),
            galley.size(),
        );
        parts.name = used;
        painter.galley(snap(painter, area.center_top()), galley, color);
    }
    parts
}

fn paint_small(ui: &Ui, cx: &mut Cx, entry: &FileEntry, state: ItemState, cell: Rect) -> ItemParts {
    let painter = ui.painter();
    let inset = if cx.settings.compact_view { 0.0 } else { 2.0 };
    let frame = cell.shrink2(vec2(1.0, inset));
    paint_highlight(painter, frame, state, cx);
    let icon = Rect::from_min_size(
        pos2(frame.left() + 5.0, cell.center().y - 8.0),
        vec2(16.0, 16.0),
    );
    cx.images
        .paint_entry(painter, icon, entry, false, state.dimmed);
    let area = Rect::from_min_max(
        pos2(icon.right() + 4.0, cell.top()),
        pos2(frame.right() - 6.0, cell.bottom()),
    );
    paint_name(ui, cx, entry, state, area, icon)
}

/// The name on one line, next to the icon.
fn paint_name(
    ui: &Ui,
    cx: &Cx,
    entry: &FileEntry,
    state: ItemState,
    area: Rect,
    icon: Rect,
) -> ItemParts {
    let mut parts = ItemParts {
        grip: icon.union(area),
        name: area,
        elided: false,
    };
    if !state.renaming {
        let color = if state.dimmed {
            cx.colors.text_secondary
        } else {
            cx.colors.text
        };
        let name = entry.display_name(cx.settings.show_extensions);
        let (used, elided) =
            text_in_rect(ui.painter(), area, Align::Min, name, regular(TEXT), color);
        parts.name = Rect::from_x_y_ranges(used.x_range(), area.y_range());
        parts.grip = icon.union(parts.name);
        parts.elided = elided;
    }
    parts
}

fn paint_tile(ui: &Ui, cx: &mut Cx, entry: &FileEntry, state: ItemState, cell: Rect) -> ItemParts {
    let painter = ui.painter();
    let frame = cell.shrink(2.0);
    paint_highlight(painter, frame, state, cx);
    let icon = Rect::from_min_size(
        pos2(frame.left() + 4.0, frame.center().y - 24.0),
        vec2(48.0, 48.0),
    );
    cx.images
        .paint_entry(painter, icon, entry, true, state.dimmed);

    let mut lines = vec![entry.file_type.to_string()];
    if !entry.is_dir {
        lines.push(entry.size_str.clone());
    }
    let line = 16.0;
    let top = frame.center().y - line * (lines.len() + 1) as f32 / 2.0;
    let row = |index: usize| {
        Rect::from_min_max(
            pos2(icon.right() + 6.0, top + index as f32 * line),
            pos2(frame.right() - 6.0, top + (index + 1) as f32 * line),
        )
    };
    for (index, text) in lines.iter().enumerate() {
        text_in_rect(
            painter,
            row(index + 1),
            Align::Min,
            text,
            regular(TEXT),
            cx.colors.text_secondary,
        );
    }
    paint_name(ui, cx, entry, state, row(0), icon)
}

fn paint_content(
    ui: &Ui,
    cx: &mut Cx,
    entry: &FileEntry,
    state: ItemState,
    cell: Rect,
) -> ItemParts {
    let painter = ui.painter();
    let colors = cx.colors;
    let frame = cell.shrink(1.0);
    paint_highlight(painter, frame, state, cx);
    divider_h(
        painter,
        cell.left() + 4.0..=cell.right() - 4.0,
        cell.bottom(),
        colors.divider,
    );
    let icon = Rect::from_min_size(
        pos2(frame.left() + 10.0, frame.center().y - 16.0),
        vec2(32.0, 32.0),
    );
    cx.images
        .paint_entry(painter, icon, entry, true, state.dimmed);

    let middle = frame.left() + frame.width() * 0.62;
    let line = |left: f32, right: f32, index: f32| {
        Rect::from_min_max(
            pos2(left, frame.center().y - 18.0 + index * 18.0),
            pos2(right, frame.center().y + index * 18.0),
        )
    };
    let left = icon.right() + 10.0;
    let mut cells = vec![
        (
            line(left, middle - 12.0, 1.0),
            format!("Type: {}", entry.file_type),
        ),
        (
            line(middle, frame.right() - 8.0, 0.0),
            format!("Date modified: {}", entry.modified_str),
        ),
    ];
    if !entry.is_dir {
        let size = format!("Size: {}", entry.size_str);
        cells.push((line(middle, frame.right() - 8.0, 1.0), size));
    }
    for (area, text) in cells {
        text_in_rect(
            painter,
            area,
            Align::Min,
            &text,
            regular(TEXT),
            colors.text_secondary,
        );
    }
    paint_name(ui, cx, entry, state, line(left, middle - 12.0, 0.0), icon)
}
