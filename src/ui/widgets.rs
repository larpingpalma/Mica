use crate::theme::ThemeColors;
use crate::theme::metrics::CONTROL_RADIUS;
use crate::theme::motion;
use crate::ui::icons::Icon;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use std::hash::Hash;
use std::sync::Arc;

/// Lay out text on one line, or a few, and end it with "…" if it does not fit.
pub fn elide(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    rows: usize,
    center: bool,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, width.max(1.0));
    job.wrap = TextWrapping {
        max_width: width.max(1.0),
        max_rows: rows,
        break_anywhere: rows == 1,
        overflow_character: Some('…'),
    };
    if center {
        job.halign = egui::Align::Center;
    }
    painter.layout_job(job)
}

/// One line of text, vertically centred in `rect` and cut off with "…". Returns its area and
/// whether something is missing.
pub fn text_in_rect(
    painter: &Painter,
    rect: Rect,
    align: egui::Align,
    text: &str,
    font: FontId,
    color: Color32,
) -> (Rect, bool) {
    let galley = elide(painter, text, font, color, rect.width(), 1, false);
    let size = galley.size();
    let x = match align {
        egui::Align::Min => rect.left(),
        egui::Align::Center => rect.center().x - size.x / 2.0,
        egui::Align::Max => rect.right() - size.x,
    };
    let pos = snap(painter, pos2(x, rect.center().y - size.y / 2.0));
    let elided = galley.elided;
    painter.galley(pos, galley, color);
    (Rect::from_min_size(pos, size), elided)
}

pub fn snap(painter: &Painter, pos: Pos2) -> Pos2 {
    let ppp = painter.pixels_per_point();
    ((pos.to_vec2() * ppp).round() / ppp).to_pos2()
}

/// A mouse button went down on this. A quick click is already over at the end of the frame.
pub fn was_pressed(ui: &Ui, response: &Response) -> bool {
    ui.input(|i| i.pointer.any_pressed())
        && (response.is_pointer_button_down_on()
            || response.clicked()
            || response.secondary_clicked())
}

/// Make a painted control known to screen readers.
pub fn describe(response: &Response, kind: Role, enabled: bool, label: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, enabled, label));
}

pub fn describe_selected(response: &Response, kind: Role, selected: bool, label: &str) {
    response.widget_info(|| WidgetInfo::selected(kind, true, selected, label));
}

pub fn interact(ui: &Ui, rect: Rect, id: impl Hash + std::fmt::Debug, sense: Sense) -> Response {
    ui.interact(rect, ui.scope_id().with(id), sense)
}

/// The rounded fill behind a hovered or pressed control.
pub fn paint_button_fill(painter: &Painter, rect: Rect, response: &Response, colors: &ThemeColors) {
    painter.rect_filled(rect, CONTROL_RADIUS, colors.button_fill(response));
}

/// A flat button with just an icon.
pub fn icon_button(
    ui: &Ui,
    rect: Rect,
    icon: Icon,
    size: f32,
    enabled: bool,
    label: &str,
    colors: &ThemeColors,
) -> Response {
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
    icon.paint(ui.painter(), rect, size, colors, enabled);
    response.on_hover_text(label)
}

/// The width of a line of text.
pub fn text_width(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

pub fn divider_h(painter: &Painter, x: std::ops::RangeInclusive<f32>, y: f32, color: Color32) {
    let y = painter.round_to_pixel_center(y);
    painter.hline(x, y, Stroke::new(1.0, color));
}

pub fn divider_v(painter: &Painter, x: f32, y: std::ops::RangeInclusive<f32>, color: Color32) {
    let x = painter.round_to_pixel_center(x);
    painter.vline(x, y, Stroke::new(1.0, color));
}

/// A standard Windows 11 button with a border.
pub fn push_button(ui: &mut Ui, label: &str, primary: bool, colors: &ThemeColors) -> Response {
    let font = crate::theme::fonts::regular(13.0);
    let width = text_width(ui.painter(), label, font.clone()).max(80.0) + 24.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    describe(&response, Role::Button, true, label);
    let (fill, text) = if primary {
        let mut strength = 1.0 - 0.1 * motion::hover(ui.ctx(), response.id, response.hovered());
        if response.is_pointer_button_down_on() {
            strength = 0.8;
        }
        (colors.accent.gamma_multiply(strength), colors.on_accent)
    } else {
        let fill = colors.fill(&response, colors.input_bg, colors.input_hover_bg);
        (fill, colors.text)
    };
    ui.painter().rect(
        rect,
        CONTROL_RADIUS,
        fill,
        Stroke::new(1.0, colors.input_border),
        StrokeKind::Inside,
    );
    if response.has_focus() {
        focus_ring(ui.painter(), rect.expand(2.0), colors);
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, text);
    response
}

/// The outline around whatever the keyboard would act on.
pub fn focus_ring(painter: &Painter, rect: Rect, colors: &ThemeColors) {
    painter.rect_stroke(
        rect,
        CONTROL_RADIUS,
        Stroke::new(1.0, colors.text.gamma_multiply(0.75)),
        StrokeKind::Inside,
    );
}
