//! Short, quiet transitions. All of them are off when animation effects are turned off in the
//! settings of Windows.

use egui::{Color32, Context, Id, Ui, UiBuilder, Vec2};

/// How long menus take to appear and folders in the sidebar to open, in seconds.
pub const STANDARD: f32 = 0.12;
const HOVER: f32 = 0.09;
const GLIDE: f32 = 0.14;
const ARRIVE: f32 = 0.16;

fn duration(ctx: &Context, seconds: f32) -> f32 {
    if ctx.global_style().animation_time > 0.0 {
        seconds
    } else {
        0.0
    }
}

/// How strongly something is highlighted, from 0 to 1, while the mouse comes and goes.
pub fn hover(ctx: &Context, id: Id, hovered: bool) -> f32 {
    ctx.animate_bool_with_time(id.with("hover"), hovered, duration(ctx, HOVER))
}

/// How far something is open, from 0 to 1.
pub fn openness(ctx: &Context, id: Id, open: bool) -> f32 {
    ctx.animate_bool_responsive(id.with("open"), open)
}

/// Follow a position that jumps.
pub fn glide(ctx: &Context, id: Id, position: f32) -> f32 {
    ctx.animate_value_with_time(id.with("glide"), position, duration(ctx, GLIDE))
}

pub fn mix(from: Color32, to: Color32, amount: f32) -> Color32 {
    from.lerp_to_gamma(to, amount)
}

/// How much of something that showed up at `since` is there already, from 0 to 1.
pub fn arrival(ctx: &Context, since: f64) -> f32 {
    // Half a frame ahead, so the first one is not empty.
    let age = ctx.input(|i| (i.time - since) as f32 + i.predicted_dt / 2.0);
    let amount = ease(age, duration(ctx, ARRIVE));
    if amount < 1.0 {
        ctx.request_repaint();
    }
    amount
}

/// Fast at first, then slower.
pub fn ease(age: f32, duration: f32) -> f32 {
    if age >= duration {
        return 1.0;
    }
    1.0 - (1.0 - (age / duration).clamp(0.0, 1.0)).powi(3)
}

/// Fade content in while it moves the last bit into place.
pub fn settle<R>(ui: &mut Ui, amount: f32, from: Vec2, content: impl FnOnce(&mut Ui) -> R) -> R {
    let ppp = ui.ctx().pixels_per_point();
    // Whole pixels, or text gets blurry on the way.
    let offset = (from * (1.0 - amount) * ppp).round() / ppp;
    let builder = UiBuilder::new()
        .id_salt("settle")
        .max_rect(ui.max_rect().translate(offset));
    ui.scope_builder(builder, |ui| {
        ui.multiply_opacity(amount);
        content(ui)
    })
    .inner
}
