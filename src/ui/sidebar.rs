use crate::app::events::{AppAction, MenuTarget};
use crate::app::state::TabState;
use crate::filesystem::navigation::folder_display_name;
use crate::filesystem::places;
use crate::theme::fonts::regular;
use crate::theme::metrics::{CONTROL_RADIUS, SIDEBAR_COMPACT_ROW_HEIGHT, SIDEBAR_ROW_HEIGHT, TEXT};
use crate::theme::motion;
use crate::ui::Cx;
use crate::ui::icons::{Icon, chevron};
use crate::ui::widgets::{describe_selected, divider_h, interact, text_in_rect};
use egui::collapsing_header::CollapsingState;
use egui::{
    Align, CornerRadius, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::path::{Path, PathBuf};

const INDENT: f32 = 16.0;

struct Row<'a> {
    path: &'a Path,
    name: &'a str,
    depth: usize,
    can_expand: bool,
    pinned: bool,
    is_dir: bool,
    /// Tells apart rows that show the same folder, e.g. pinned and below This PC.
    section: &'static str,
}

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &TabState) {
    let area = ui.max_rect();
    ui.painter()
        .rect_filled(area, CornerRadius::ZERO, cx.colors.sidebar_bg);

    let mut selected = Selected {
        path: &tab.path,
        found: false,
    };
    ScrollArea::vertical()
        .id_salt("sidebar")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(8.0);
            let places = cx.places;
            let home = places::home();
            top_row(ui, cx, &mut selected, "top", &home, "Home", false);
            let (onedrive, clouds): (Vec<_>, Vec<_>) = places
                .clouds
                .iter()
                .partition(|c| c.name.starts_with("OneDrive"));
            for cloud in onedrive {
                top_row(ui, cx, &mut selected, "top", &cloud.path, &cloud.name, true);
            }

            let quick: Vec<_> = places.quick.iter().filter(|q| q.is_dir).collect();
            if !quick.is_empty() {
                group_line(ui, cx);
                for item in quick {
                    let row = Row {
                        path: &item.path,
                        name: &item.name,
                        depth: 0,
                        can_expand: false,
                        pinned: item.pinned,
                        is_dir: true,
                        section: "quick",
                    };
                    show_row(ui, cx, &mut selected, &row);
                }
            }

            group_line(ui, cx);
            for cloud in clouds {
                top_row(
                    ui,
                    cx,
                    &mut selected,
                    "bottom",
                    &cloud.path,
                    &cloud.name,
                    true,
                );
            }
            let this_pc = places::this_pc();
            top_row(ui, cx, &mut selected, "bottom", &this_pc, "This PC", true);
            top_row(
                ui,
                cx,
                &mut selected,
                "bottom",
                &places::network(),
                "Network",
                true,
            );
            let bin = places::recycle_bin();
            top_row(ui, cx, &mut selected, "bottom", &bin, "Recycle Bin", false);
            ui.add_space(8.0);
        });
}

/// Only the first row that shows the current folder is highlighted.
struct Selected<'a> {
    path: &'a Path,
    found: bool,
}

fn group_line(ui: &mut Ui, cx: &Cx) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    divider_h(
        ui.painter(),
        rect.left() + 12.0..=rect.right() - 12.0,
        rect.center().y,
        cx.colors.divider,
    );
}

fn top_row(
    ui: &mut Ui,
    cx: &mut Cx,
    selected: &mut Selected,
    section: &'static str,
    path: &Path,
    name: &str,
    can_expand: bool,
) {
    show_tree(ui, cx, selected, section, path, name, 0, can_expand);
}

#[allow(clippy::too_many_arguments)]
fn show_tree(
    ui: &mut Ui,
    cx: &mut Cx,
    selected: &mut Selected,
    section: &'static str,
    path: &Path,
    name: &str,
    depth: usize,
    can_expand: bool,
) {
    // Folders whose content is known to be empty lose their arrow.
    let known_empty = cx.state.subfolders.get(path).is_some_and(Vec::is_empty);
    let row = Row {
        path,
        name,
        depth,
        can_expand: can_expand && !known_empty,
        pinned: false,
        is_dir: true,
        section,
    };
    show_row(ui, cx, selected, &row);
    if !can_expand || depth > 24 {
        return;
    }
    let is_open = cx.state.expanded.contains(path);
    let id = ui.scope_id().with((section, path, "folders"));
    let mut body = CollapsingState::load_with_default_open(ui.ctx(), id, is_open);
    body.set_open(is_open);
    body.show_body_unindented(ui, |ui| {
        show_subfolders(ui, cx, selected, section, path, depth);
    });
}

fn show_subfolders(
    ui: &mut Ui,
    cx: &mut Cx,
    selected: &mut Selected,
    section: &'static str,
    path: &Path,
    depth: usize,
) {
    let children: Vec<(PathBuf, String)> = if places::is_this_pc(path) {
        let drives = cx.places.drives.iter();
        drives.map(|d| (d.path.clone(), d.name.clone())).collect()
    } else {
        cx.subfolders(path)
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                let name = folder_display_name(&p);
                (p, name)
            })
            .collect()
    };
    for (child, name) in children {
        show_tree(ui, cx, selected, section, &child, &name, depth + 1, true);
    }
}

fn show_row(ui: &mut Ui, cx: &mut Cx, selected: &mut Selected, row: &Row) {
    let colors = cx.colors;
    let height = if cx.settings.compact_view {
        SIDEBAR_COMPACT_ROW_HEIGHT
    } else {
        SIDEBAR_ROW_HEIGHT
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        selected.found |= selected.path == row.path;
        return;
    }
    let is_selected = !selected.found && selected.path == row.path;
    selected.found |= is_selected;

    let id = (row.section, row.path);
    let response = interact(ui, rect, id, Sense::click());
    describe_selected(&response, Role::TreeItem, is_selected, row.name);

    let left = rect.left() + row.depth as f32 * INDENT;
    let pill = Rect::from_min_max(
        pos2(rect.left() + 5.0, rect.top() + 1.0),
        pos2(rect.right() - 5.0, rect.bottom() - 1.0),
    );
    let hover = motion::hover(ui.ctx(), response.id, response.hovered());
    let fill = colors.row_fill(is_selected, hover);
    ui.painter().rect_filled(pill, CONTROL_RADIUS, fill);
    if cx.is_drop_target(row.path) {
        ui.painter().rect(
            pill,
            CONTROL_RADIUS,
            colors.selected,
            Stroke::new(1.0, colors.accent),
            StrokeKind::Inside,
        );
    }

    if row.can_expand {
        let is_open = cx.state.expanded.contains(row.path);
        let area = Rect::from_min_size(pos2(left + 7.0, rect.top()), vec2(20.0, height));
        let arrow = interact(ui, area, (id, "arrow"), Sense::click());
        let label = if is_open { "Collapse" } else { "Expand" };
        crate::ui::widgets::describe(&arrow, Role::Button, true, &format!("{label} {}", row.name));
        let turn = motion::openness(ui.ctx(), arrow.id, is_open);
        chevron(ui.painter(), area.center(), 10.0, turn, colors.text);
        if arrow.clicked() {
            if is_open {
                cx.state.expanded.remove(row.path);
            } else {
                cx.state.expanded.insert(row.path.to_path_buf());
            }
        }
    }

    let icon_rect = Rect::from_min_size(pos2(left + 35.0, rect.center().y - 8.0), vec2(16.0, 16.0));
    let painter = ui.painter().clone();
    cx.paint_place(&painter, icon_rect, row.path);

    let mut text_right = rect.right() - 10.0;
    if row.pinned {
        let pin = Rect::from_min_size(pos2(rect.right() - 38.0, rect.top()), vec2(20.0, height));
        text_right = pin.left() - 2.0;
        Icon::PINNED.paint_with(
            ui.painter(),
            pin,
            12.0,
            colors.text_secondary,
            colors.text_secondary,
        );
    }
    let text_rect = Rect::from_min_max(
        pos2(left + 56.0, rect.top()),
        pos2(text_right, rect.bottom()),
    );
    let (_, elided) = text_in_rect(
        ui.painter(),
        text_rect,
        Align::Min,
        row.name,
        regular(TEXT),
        colors.text,
    );

    if !places::is_virtual(row.path) || places::is_recycle_bin(row.path) {
        cx.drops.add(rect, row.path, row.name);
    }
    if response.clicked() {
        if ui.input(|i| i.modifiers.command) {
            cx.act(AppAction::OpenInNewTab(row.path.to_path_buf()));
        } else {
            cx.act(AppAction::Navigate(row.path.to_path_buf()));
        }
    } else if response.middle_clicked() {
        cx.act(AppAction::OpenInNewTab(row.path.to_path_buf()));
    } else if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        cx.act(AppAction::OpenContextMenu {
            pos,
            target: MenuTarget::Place {
                path: row.path.to_path_buf(),
                is_dir: row.is_dir,
                pinned: row.pinned,
            },
        });
    }
    if response.double_clicked() && row.can_expand {
        cx.state.expanded.insert(row.path.to_path_buf());
    }
    if elided {
        response.on_hover_text(row.name);
    } else if !places::is_virtual(row.path) {
        response.on_hover_text(row.path.display().to_string());
    }
}
