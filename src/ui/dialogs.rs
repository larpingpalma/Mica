use crate::theme::ThemeColors;
use crate::theme::fonts::{regular, semibold};
use crate::ui::widgets::push_button;
use egui::{Context, Frame, Key, Margin, Modal, RichText, Stroke, vec2};

/// Tell the user that something did not work. Returns whether the message was dismissed.
pub fn show_message(ctx: &Context, title: &str, text: &str, colors: &ThemeColors) -> bool {
    show(ctx, title, text, &["OK"], colors).is_some()
}

/// Ask before something that affects many files or cannot be undone. Returns the answer once
/// there is one.
pub fn ask(
    ctx: &Context,
    title: &str,
    text: &str,
    yes: &str,
    colors: &ThemeColors,
) -> Option<bool> {
    show(ctx, title, text, &[yes, "Cancel"], colors).map(|button| button == 0)
}

/// The first button is the one that Enter presses. Escape presses the last.
fn show(
    ctx: &Context,
    title: &str,
    text: &str,
    buttons: &[&str],
    colors: &ThemeColors,
) -> Option<usize> {
    let frame = Frame::NONE
        .fill(colors.menu_bg)
        .stroke(Stroke::new(1.0, colors.menu_border))
        .corner_radius(8)
        .inner_margin(Margin::same(24))
        .shadow(ctx.global_style().visuals.popup_shadow);
    let modal = Modal::new(egui::Id::unique("message"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 96.0).clamp(160.0, 400.0));
            ui.label(RichText::new(title).font(semibold(18.0)).color(colors.text));
            ui.add_space(12.0);
            ui.label(RichText::new(text).font(regular(13.0)).color(colors.text));
            ui.add_space(24.0);
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 32.0),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let mut pressed = None;
                    for (index, label) in buttons.iter().enumerate().rev() {
                        if push_button(ui, label, index == 0, colors).clicked() {
                            pressed = Some(index);
                        }
                    }
                    pressed
                },
            )
            .inner
        });
    let enter = ctx.input(|i| i.key_pressed(Key::Enter)).then_some(0);
    let close = modal.should_close().then(|| buttons.len() - 1);
    modal.inner.or(enter).or(close)
}
