//! Home: Quick access as tiles, and recently used files below.

use crate::app::events::{AppAction, MenuTarget};
use crate::app::state::TabState;
use crate::filesystem::drives::DriveInfo;
use crate::filesystem::navigation::folder_display_name;
use crate::theme::fonts::{regular, semibold};
use crate::theme::metrics::TEXT;
use crate::theme::motion;
use crate::ui::Cx;
use crate::ui::details_view::paint_highlight;
use crate::ui::file_view::{ItemState, MARGIN};
use crate::ui::icons::{Icon, chevron};
use crate::ui::widgets::{
    describe, describe_selected, divider_h, interact, text_in_rect, was_pressed,
};
use crate::windows::format::date_time;
use egui::{
    Align, Align2, Key, PointerButton, Rect, Response, Role, ScrollArea, Sense, Ui, pos2, vec2,
};
use std::path::{Path, PathBuf};

const TILE_WIDTH: f32 = 284.0;
const TILE_HEIGHT: f32 = 60.0;
const FILE_ROW: f32 = 28.0;

pub struct Tile<'a> {
    pub path: &'a Path,
    pub name: &'a str,
    pub detail: String,
    pub pinned: bool,
    pub drive: Option<&'a DriveInfo>,
}

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState) {
    let places = cx.places;
    let folders: Vec<_> = places.quick.iter().filter(|q| q.is_dir).collect();
    let files: Vec<_> = places.quick.iter().filter(|q| !q.is_dir).collect();

    if cx.keys {
        let order: Vec<_> = folders
            .iter()
            .chain(&files)
            .map(|q| q.path.clone())
            .collect();
        let is_file: Vec<_> = files.iter().map(|q| q.path.clone()).collect();
        handle_keys(ui, cx, tab, &order, &is_file, TILE_WIDTH);
    }
    let area = ui.max_rect();
    ScrollArea::vertical()
        .id_salt(("home", tab.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            clear_on_background_click(ui, area, tab);
            ui.add_space(8.0);
            let collapsed = cx.state.quick_access_collapsed;
            if group_header(ui, cx, "Quick access", collapsed) {
                cx.state.quick_access_collapsed = !collapsed;
            }
            if !collapsed {
                let tiles: Vec<Tile> = folders
                    .iter()
                    .map(|q| Tile {
                        path: &q.path,
                        name: &q.name,
                        detail: location(cx, &q.path),
                        pinned: q.pinned,
                        drive: None,
                    })
                    .collect();
                show_tiles(ui, cx, tab, &tiles, TILE_WIDTH);
            }

            ui.add_space(12.0);
            let collapsed = cx.state.recent_collapsed;
            if group_header(ui, cx, "Recent", collapsed) {
                cx.state.recent_collapsed = !collapsed;
            }
            if collapsed {
                return;
            }
            if files.is_empty() {
                hint(
                    ui,
                    cx,
                    "After you've opened some files, we'll show the most recent ones here.",
                );
            }
            for file in files {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), FILE_ROW), Sense::hover());
                let rect = rect.shrink2(vec2(MARGIN, 0.0));
                let response = place(ui, cx, tab, rect, &file.path, &file.name, false, false);
                let icon = Rect::from_min_size(
                    pos2(rect.left() + 6.0, rect.center().y - 8.0),
                    vec2(16.0, 16.0),
                );
                let painter = ui.painter();
                cx.images.paint_path(painter, icon, &file.path);
                let columns = [0.42, 0.62, 1.0].map(|part| rect.left() + rect.width() * part);
                let cell = |from: f32, to: f32| {
                    Rect::from_min_max(pos2(from, rect.top()), pos2(to - 12.0, rect.bottom()))
                };
                let colors = cx.colors;
                let texts = [
                    (
                        cell(icon.right() + 6.0, columns[0]),
                        file.name.clone(),
                        colors.text,
                    ),
                    (
                        cell(columns[0], columns[1]),
                        date_time(file.accessed),
                        colors.text_secondary,
                    ),
                    (
                        cell(columns[1], columns[2]),
                        location(cx, &file.path),
                        colors.text_secondary,
                    ),
                ];
                for (area, text, color) in texts {
                    text_in_rect(painter, area, Align::Min, &text, regular(TEXT), color);
                }
                response.on_hover_text(file.path.display().to_string());
            }
            ui.add_space(16.0);
        });
}

/// Where a place is, the short way Explorer puts it.
fn location(cx: &Cx, path: &Path) -> String {
    let Some(parent) = path.parent() else {
        return String::new();
    };
    if cx.places.known.iter().any(|k| k.path == path) {
        return "Stored locally".to_owned();
    }
    let parts: Vec<String> = parent
        .ancestors()
        .take(2)
        .map(folder_display_name)
        .collect();
    parts.into_iter().rev().collect::<Vec<_>>().join(r"\")
}

pub fn hint(ui: &mut Ui, cx: &Cx, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        regular(TEXT),
        cx.colors.text_secondary,
    );
}

pub fn clear_on_background_click(ui: &Ui, area: Rect, tab: &mut TabState) {
    let background = interact(ui, area, "background", Sense::CLICK);
    if was_pressed(ui, &background) {
        tab.focus = None;
    }
}

/// A heading that folds the group below it. Returns whether it was clicked.
pub fn group_header(ui: &mut Ui, cx: &Cx, title: &str, collapsed: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let rect = rect.shrink2(vec2(MARGIN - 4.0, 2.0));
    let response = interact(ui, rect, title, Sense::click());
    describe(&response, Role::DisclosureTriangle, true, title);
    let colors = &cx.colors;
    crate::ui::widgets::paint_button_fill(ui.painter(), rect, &response, colors);
    chevron(
        ui.painter(),
        pos2(rect.left() + 12.0, rect.center().y),
        9.0,
        motion::openness(ui.ctx(), response.id, !collapsed),
        colors.text_secondary,
    );
    let area = Rect::from_min_max(pos2(rect.left() + 26.0, rect.top()), rect.max);
    let (used, _) = text_in_rect(
        ui.painter(),
        area,
        Align::Min,
        title,
        semibold(TEXT),
        colors.text,
    );
    if collapsed {
        divider_h(
            ui.painter(),
            used.right() + 12.0..=rect.right() - 8.0,
            rect.center().y,
            colors.divider,
        );
    }
    response.clicked()
}

/// The behaviour shared by everything on Home and This PC. Paints only the highlight.
#[allow(clippy::too_many_arguments)]
fn place(
    ui: &Ui,
    cx: &mut Cx,
    tab: &mut TabState,
    rect: Rect,
    path: &Path,
    name: &str,
    is_dir: bool,
    pinned: bool,
) -> Response {
    let response = interact(ui, rect, ("place", path), Sense::CLICK | Sense::DRAG);
    let selected = tab.focus.as_deref() == Some(path);
    describe_selected(&response, Role::ListItem, selected, name);
    let state = ItemState {
        selected,
        hover: motion::hover(ui.ctx(), response.id, response.hovered()),
        focused: selected && cx.show_focus,
        drop_target: is_dir && cx.is_drop_target(path),
        ..Default::default()
    };
    paint_highlight(ui.painter(), rect.shrink(1.0), state, cx);
    if is_dir {
        cx.drops.add(rect.intersect(ui.clip_rect()), path, name);
    }

    if was_pressed(ui, &response) {
        cx.show_focus = false;
        cx.state.drag_handled = false;
        tab.focus = Some(path.to_path_buf());
    }
    if response.double_clicked() {
        cx.act(AppAction::Open(vec![path.to_path_buf()]));
    } else if response.middle_clicked() && is_dir {
        cx.act(AppAction::OpenInNewTab(path.to_path_buf()));
    } else if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        cx.act(AppAction::OpenContextMenu {
            pos,
            target: MenuTarget::Place {
                path: path.to_path_buf(),
                is_dir,
                pinned,
            },
        });
    } else if response.dragged_by(PointerButton::Primary) && !cx.state.drag_handled {
        cx.state.drag_handled = true;
        cx.act(AppAction::StartDrag(vec![path.to_path_buf()]));
    }
    response
}

pub fn show_tiles(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState, tiles: &[Tile], width: f32) {
    let across = tiles_across(ui.available_width(), width);
    let rows = tiles.len().div_ceil(across);
    let size = vec2(ui.available_width(), rows as f32 * TILE_HEIGHT);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    for (index, tile) in tiles.iter().enumerate() {
        let offset = vec2(
            MARGIN - 4.0 + (index % across) as f32 * width,
            (index / across) as f32 * TILE_HEIGHT,
        );
        let rect = Rect::from_min_size(area.min + offset, vec2(width, TILE_HEIGHT));
        if ui.is_rect_visible(rect) {
            show_tile(ui, cx, tab, tile, rect);
        }
    }
}

fn tiles_across(available: f32, width: f32) -> usize {
    ((available - MARGIN) / width).floor().max(1.0) as usize
}

fn show_tile(ui: &Ui, cx: &mut Cx, tab: &mut TabState, tile: &Tile, rect: Rect) {
    let response = place(ui, cx, tab, rect, tile.path, tile.name, true, tile.pinned);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let colors = cx.colors;
    let icon = Rect::from_min_size(
        pos2(rect.left() + 6.0, rect.center().y - 24.0),
        vec2(48.0, 48.0),
    );
    cx.images.paint_path(&painter, icon, tile.path);

    let left = icon.right() + 8.0;
    let right = rect.right() - 12.0;
    let line =
        |center: f32| Rect::from_min_max(pos2(left, center - 8.0), pos2(right, center + 8.0));
    let (name_y, detail_y) = if tile.drive.is_some() {
        (rect.top() + 14.0, rect.bottom() - 11.0)
    } else {
        (rect.center().y - 8.0, rect.center().y + 8.0)
    };
    let (used, elided) = text_in_rect(
        &painter,
        line(name_y),
        Align::Min,
        tile.name,
        regular(TEXT),
        colors.text,
    );
    let mut detail_left = left;
    if tile.pinned {
        let pin = Rect::from_min_size(pos2(left - 1.0, detail_y - 7.0), vec2(14.0, 14.0));
        Icon::PIN.paint_with(
            &painter,
            pin,
            10.0,
            colors.text_secondary,
            colors.text_secondary,
        );
        detail_left += 16.0;
    }
    let mut detail = line(detail_y);
    detail.min.x = detail_left;
    text_in_rect(
        &painter,
        detail,
        Align::Min,
        &tile.detail,
        regular(TEXT),
        colors.text_secondary,
    );
    if let Some(drive) = tile.drive
        && drive.total_bytes > 0
    {
        let bar = Rect::from_min_size(
            pos2(left, used.bottom() + 2.0),
            vec2((right - left).min(180.0), 12.0),
        );
        painter.rect_filled(bar, 0, colors.drive_track);
        let mut fill = bar.shrink(1.0);
        fill.set_width(fill.width() * drive.usage_ratio());
        let color = if drive.is_nearly_full() {
            colors.drive_full
        } else {
            egui::Color32::from_rgb(0x26, 0xA0, 0xDA)
        };
        painter.rect_filled(fill, 0, color);
    }
    if elided {
        response.on_hover_text(tile.name);
    } else if tile.drive.is_none() {
        response.on_hover_text(tile.path.display().to_string());
    }
}

/// Move between places with the arrow keys and open them with Enter.
pub fn handle_keys(
    ui: &Ui,
    cx: &mut Cx,
    tab: &mut TabState,
    order: &[PathBuf],
    files: &[PathBuf],
    tile_width: f32,
) {
    if order.is_empty() {
        return;
    }
    let across = tiles_across(ui.available_width(), tile_width);
    let tiles = order.len() - files.len();
    let last = order.len() - 1;
    let focus = tab
        .focus
        .as_ref()
        .and_then(|f| order.iter().position(|p| p == f));
    let (key, enter) = ui.input(|i| {
        let keys = [
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
            Key::Home,
            Key::End,
        ];
        let plain = i.modifiers.is_none();
        (
            keys.into_iter().find(|k| plain && i.key_pressed(*k)),
            plain && i.key_pressed(Key::Enter),
        )
    });
    if enter && let Some(index) = focus {
        cx.act(AppAction::Open(vec![order[index].clone()]));
    }
    let Some(key) = key else {
        return;
    };
    let target = match (focus, key) {
        (_, Key::Home) | (None, _) => 0,
        (_, Key::End) => last,
        (Some(i), Key::ArrowLeft) => i.saturating_sub(1),
        (Some(i), Key::ArrowRight) => (i + 1).min(last),
        // The files are one below the other, the tiles are not.
        (Some(i), Key::ArrowUp) if i >= tiles => i.saturating_sub(1),
        (Some(i), Key::ArrowUp) if i >= across => i - across,
        (Some(i), Key::ArrowUp) => i,
        (Some(i), _) if i >= tiles => (i + 1).min(last),
        (Some(i), _) if i + across < tiles => i + across,
        (Some(_), _) => tiles.min(last),
    };
    tab.focus = Some(order[target].clone());
    cx.show_focus = true;
}
