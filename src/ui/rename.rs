use crate::app::events::AppAction;
use crate::app::state::TabState;
use crate::filesystem::metadata::ViewMode;
use crate::theme::fonts::regular;
use crate::theme::metrics::TEXT;
use crate::ui::Cx;
use crate::ui::navigation::select_range;
use crate::ui::widgets::text_width;
use egui::{Align2, Color32, Key, Rect, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

const FORBIDDEN: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// The text field that replaces a file name while renaming.
pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState, name: Rect, list: Rect) {
    let centered = matches!(
        tab.view_mode,
        ViewMode::ExtraLargeIcons | ViewMode::LargeIcons | ViewMode::MediumIcons
    );
    let Some(rename) = &mut tab.rename else {
        return;
    };
    let colors = cx.colors;
    let font = regular(TEXT);

    // Grow with the text, like Explorer does.
    let wanted = text_width(ui.painter(), &rename.text, font.clone()) + 16.0;
    let rect = if centered {
        Rect::from_min_size(name.min, vec2(name.width(), 22.0))
    } else {
        let width = wanted.clamp(60.0, (list.right() - name.left() - 8.0).max(60.0));
        Rect::from_min_size(
            pos2(name.left() - 4.0, name.center().y - 11.0),
            vec2(width, 22.0),
        )
    };
    let fill = if colors.is_dark {
        Color32::from_rgb(0x1F, 0x1F, 0x1F)
    } else {
        Color32::WHITE
    };
    ui.painter().rect(
        rect,
        2,
        fill,
        Stroke::new(1.0, colors.accent),
        StrokeKind::Inside,
    );

    let id = ui.scope_id().with(("rename", &rename.path));
    let edit = TextEdit::singleline(&mut rename.text)
        .id(id)
        .font(font)
        .frame(egui::Frame::NONE)
        .align(if centered {
            Align2::CENTER_CENTER
        } else {
            Align2::LEFT_CENTER
        })
        .margin(egui::Margin::ZERO)
        .desired_width(rect.width() - 8.0);
    let response = ui.put(rect.shrink2(vec2(4.0, 1.0)), edit);

    if std::mem::take(&mut rename.start) {
        response.request_focus();
        select_range(ui, id, 0, rename.stem_len);
        return;
    }
    if response.changed() && rename.text.contains(FORBIDDEN) {
        rename.text.retain(|c| !FORBIDDEN.contains(&c));
        cx.state.name_hint = Some(std::time::Instant::now());
    }
    let hint_time = std::time::Duration::from_secs(4);
    if let Some(since) = cx.state.name_hint {
        if since.elapsed() < hint_time {
            ui.ctx().request_repaint_after(hint_time);
            egui::Tooltip::always_open(
                ui.ctx().clone(),
                ui.layer_id(),
                id.with("hint"),
                egui::PopupAnchor::from(rect),
            )
            .show(|ui| {
                ui.label(
                    egui::RichText::new(
                        "A file name can't contain any of the following characters:\n\\ / : * ? \" < > |",
                    )
                    .font(regular(TEXT)),
                );
            });
        } else {
            cx.state.name_hint = None;
        }
    }

    if response.lost_focus() {
        cx.state.name_hint = None;
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            cx.act(AppAction::CancelRename);
        } else {
            cx.act(AppAction::CommitRename(rename.text.clone()));
        }
    }
}
