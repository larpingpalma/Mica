//! The panes on the right: facts about the selection, or a preview of the file.

use crate::app::events::AppAction;
use crate::app::state::TabState;
use crate::config::settings::SidePaneMode;
use crate::filesystem::metadata::FileEntry;
use crate::filesystem::places;
use crate::theme::fonts::{regular, semibold};
use crate::theme::metrics::{CONTROL_RADIUS, TEXT};
use crate::theme::motion;
use crate::ui::Cx;
use crate::ui::icons::Icon;
use crate::ui::status_bar::plural;
use crate::ui::widgets::{describe, elide, icon_button, interact, text_in_rect, text_width};
use crate::windows::file_operations::RecycledItem;
use crate::windows::format::{byte_size, date_time};
use egui::{
    Align, Align2, CornerRadius, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::path::{Path, PathBuf};

const MARGIN: f32 = 16.0;

/// `amount` is how much of the pane is there already, from 0 to 1.
pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &TabState, mode: SidePaneMode, amount: f32) {
    let area = ui.max_rect();
    ui.painter()
        .rect_filled(area, CornerRadius::ZERO, cx.colors.content_bg);
    motion::settle(ui, amount, vec2(16.0, 0.0), |ui| match mode {
        SidePaneMode::None => {}
        SidePaneMode::Details => show_details(ui, cx, tab),
        SidePaneMode::Preview => show_preview(ui, cx, tab),
    });
}

fn show_details(ui: &mut Ui, cx: &mut Cx, tab: &TabState) {
    let colors = cx.colors;
    ScrollArea::vertical()
        .id_salt("details-pane")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let entry = (tab.selected_count == 1)
                .then(|| tab.selected_entries().next())
                .flatten();
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
            let card = rect.shrink2(vec2(MARGIN, 12.0));
            let size = card.size().min_elem() - 24.0;
            let picture = Rect::from_center_size(card.center(), vec2(card.width() - 24.0, size));
            ui.painter()
                .rect_filled(card, CONTROL_RADIUS, colors.card_bg);
            let icon = Rect::from_center_size(card.center(), vec2(96.0, 96.0));
            let painter = ui.painter().clone();
            match entry {
                Some(entry) if entry.is_image() => {
                    let big = picture.width().max(picture.height());
                    let square = Rect::from_center_size(card.center(), vec2(big, big));
                    let clip = painter.with_clip_rect(card.intersect(painter.clip_rect()));
                    let square = fit_square(square, picture);
                    cx.images.paint_entry(&clip, square, entry, true, false);
                }
                Some(entry) => {
                    cx.images.paint_entry(&painter, icon, entry, true, false);
                }
                None => cx.paint_place(&painter, icon, &tab.path),
            }

            let close = Rect::from_min_size(
                pos2(card.right() - 32.0, card.top() + 4.0),
                vec2(28.0, 28.0),
            );
            if icon_button(
                ui,
                close,
                Icon::CLOSE,
                9.0,
                true,
                "Close details pane",
                &colors,
            )
            .clicked()
            {
                cx.act(AppAction::ToggleSidePane(SidePaneMode::Details));
            }

            match entry {
                Some(entry) => file_facts(ui, cx, entry),
                None if tab.selected_count > 1 => {
                    title(
                        ui,
                        cx,
                        &format!("{} selected", plural(tab.selected_count, "item")),
                    );
                    let files = tab.selected_count - tab.selected_folders;
                    let mut rows = Vec::new();
                    if files > 0 {
                        rows.push(("Files", files.to_string()));
                        rows.push(("Total size", byte_size(tab.selected_bytes)));
                    }
                    if tab.selected_folders > 0 {
                        rows.push(("Folders", tab.selected_folders.to_string()));
                    }
                    fact_rows(ui, cx, &rows);
                    let paths = tab.selected_paths();
                    if !tab.is_recycle_bin() && pane_button(ui, cx, Icon::Share, "Share") {
                        cx.act(AppAction::Share);
                    }
                    if pane_button(ui, cx, Icon::PROPERTIES, "Properties") {
                        cx.act(AppAction::ShowProperties(paths));
                    }
                }
                None => {
                    let is_list = !places::is_home(&tab.path) && !places::is_this_pc(&tab.path);
                    let text = if is_list && !tab.loading {
                        format!(
                            "{} ({})",
                            tab.folder_name(),
                            plural(tab.entries.len(), "item")
                        )
                    } else {
                        tab.folder_name()
                    };
                    title(ui, cx, &text);
                    paragraph(
                        ui,
                        cx,
                        "Select a single file to get more information and share your content.",
                    );
                }
            }
            ui.add_space(16.0);
        });
}

/// The largest square whose picture still fits: thumbnails are fitted into squares.
fn fit_square(square: Rect, limit: Rect) -> Rect {
    let side = square.width().min(limit.height().max(limit.width()));
    let side = side.min(limit.height());
    Rect::from_center_size(square.center(), vec2(side, side))
}

fn title(ui: &mut Ui, cx: &Cx, text: &str) {
    let width = ui.available_width() - 2.0 * MARGIN;
    let galley = elide(
        ui.painter(),
        text,
        semibold(14.0),
        cx.colors.text,
        width,
        4,
        false,
    );
    let size = vec2(ui.available_width(), galley.size().y + 16.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .galley(rect.min + vec2(MARGIN, 8.0), galley, cx.colors.text);
}

fn paragraph(ui: &mut Ui, cx: &Cx, text: &str) {
    let width = ui.available_width() - 2.0 * MARGIN;
    let color = cx.colors.text_secondary;
    let galley = elide(ui.painter(), text, regular(TEXT), color, width, 8, false);
    let size = vec2(ui.available_width(), galley.size().y + 12.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter()
        .galley(rect.min + vec2(MARGIN, 4.0), galley, color);
}

fn file_facts(ui: &mut Ui, cx: &mut Cx, entry: &FileEntry) {
    title(ui, cx, entry.display_name(cx.settings.show_extensions));
    if let Some(recycled) = &entry.recycled {
        if pane_button(ui, cx, Icon::UNDO, "Restore") {
            cx.act(AppAction::Restore(vec![RecycledItem {
                original: recycled.original.clone(),
                stored: entry.path.clone(),
            }]));
        }
    } else if pane_button(ui, cx, Icon::Share, "Share") {
        cx.act(AppAction::Share);
    }
    ui.add_space(8.0);
    title(ui, cx, "Details");
    let mut rows = vec![("Type", entry.file_type.to_string())];
    if !entry.is_dir || entry.recycled.is_some() {
        rows.push(("Size", entry.size_str.clone()));
    }
    if let Some(recycled) = &entry.recycled {
        rows.push(("Original location", recycled.folder.clone()));
        rows.push(("Date deleted", recycled.deleted_str.clone()));
    } else {
        let folder = entry.path.parent().unwrap_or(Path::new(""));
        rows.push(("File location", folder.display().to_string()));
    }
    rows.push(("Date modified", entry.modified_str.clone()));
    rows.push(("Date created", date_time(entry.created)));
    fact_rows(ui, cx, &rows);
    ui.add_space(8.0);
    if pane_button(ui, cx, Icon::PROPERTIES, "Properties") {
        cx.act(AppAction::ShowProperties(vec![entry.path.clone()]));
    }
}

fn fact_rows(ui: &mut Ui, cx: &Cx, rows: &[(&str, String)]) {
    for (label, value) in rows {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let rect = rect.shrink2(vec2(MARGIN, 0.0));
        let (used, _) = text_in_rect(
            ui.painter(),
            rect,
            Align::Min,
            label,
            regular(TEXT),
            cx.colors.text_secondary,
        );
        let area = Rect::from_min_max(pos2(used.right() + 16.0, rect.top()), rect.max);
        let (shown, elided) = text_in_rect(
            ui.painter(),
            area,
            Align::Max,
            value,
            regular(TEXT),
            cx.colors.text,
        );
        if elided {
            interact(ui, shown, ("fact", *label), Sense::hover()).on_hover_text(value);
        }
    }
}

/// A wide button with an icon. Returns whether it was clicked.
fn pane_button(ui: &mut Ui, cx: &Cx, icon: Icon, label: &str) -> bool {
    let colors = &cx.colors;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
    let rect = Rect::from_min_size(
        row.min + vec2(MARGIN, 4.0),
        vec2(row.width() - 2.0 * MARGIN, 32.0),
    );
    let response = interact(ui, rect, ("pane-button", label), Sense::click());
    describe(&response, Role::Button, true, label);
    let fill = colors.fill(&response, colors.input_bg, colors.input_hover_bg);
    ui.painter().rect(
        rect,
        CONTROL_RADIUS,
        fill,
        Stroke::new(1.0, colors.input_border),
        StrokeKind::Inside,
    );
    let width = text_width(ui.painter(), label, regular(TEXT));
    let left = rect.center().x - (width + 24.0) / 2.0;
    let icon_rect = Rect::from_min_size(pos2(left, rect.center().y - 8.0), vec2(16.0, 16.0));
    icon.paint(ui.painter(), icon_rect, 16.0, colors, true);
    ui.painter().text(
        pos2(left + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        regular(TEXT),
        colors.text,
    );
    response.clicked()
}

fn show_preview(ui: &mut Ui, cx: &mut Cx, tab: &TabState) {
    let entry = (tab.selected_count == 1)
        .then(|| tab.selected_entries().next())
        .flatten();
    let Some(entry) = entry else {
        cx.state.preview = None;
        message(ui, cx, "Select a file to preview.");
        return;
    };
    let area = ui.max_rect().shrink(12.0);
    let has_picture = entry.is_image()
        || matches!(
            entry.extension.as_str(),
            "pdf" | "mp4" | "mkv" | "mov" | "avi" | "webm"
        );
    if has_picture {
        let side = area.width().min(area.height());
        let rect = Rect::from_center_size(area.center(), vec2(side, side));
        let painter = ui.painter().clone();
        if cx
            .images
            .paint_entry(&painter, rect, entry, true, false)
            .is_none()
        {
            message(ui, cx, "Loading…");
        }
        return;
    }
    if entry.is_dir {
        message(ui, cx, "No preview available.");
        return;
    }

    let key: (PathBuf, u64) = (entry.path.clone(), entry.stamp());
    if cx.state.preview.as_ref() != Some(&key) {
        cx.state.preview = Some(key);
        cx.state.preview_text = None;
        cx.state.preview_loaded = false;
        cx.workers.load_text_preview(entry.path.clone());
    }
    match &cx.state.preview_text {
        Some(text) => {
            // Lay out only the visible lines, so long files stay fast.
            let lines: Vec<&str> = text.lines().collect();
            let font = egui::FontId::monospace(12.0);
            let color = cx.colors.text;
            ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                ScrollArea::both()
                    .id_salt("text-preview")
                    .auto_shrink([false, false])
                    .show_rows(ui, 16.0, lines.len(), |ui, rows| {
                        for line in &lines[rows] {
                            let line: String = line.chars().take(1000).collect();
                            let text = egui::RichText::new(line).font(font.clone()).color(color);
                            let label = egui::Label::new(text)
                                .selectable(true)
                                .wrap_mode(egui::TextWrapMode::Extend);
                            ui.add_sized_line(label);
                        }
                    });
            });
        }
        None if cx.state.preview_loaded => message(ui, cx, "No preview available."),
        None => {}
    }
}

trait AddLine {
    fn add_sized_line(&mut self, label: egui::Label);
}

impl AddLine for Ui {
    /// Every row must be exactly as tall as `show_rows` was told.
    fn add_sized_line(&mut self, label: egui::Label) {
        self.allocate_ui_with_layout(
            vec2(self.available_width(), 16.0),
            egui::Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_height(16.0);
                ui.add(label);
            },
        );
    }
}

fn message(ui: &Ui, cx: &Cx, text: &str) {
    ui.painter().text(
        ui.max_rect().center(),
        Align2::CENTER_CENTER,
        text,
        regular(TEXT),
        cx.colors.text_secondary,
    );
}
