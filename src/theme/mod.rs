pub mod colors;
pub mod fonts;
pub mod metrics;
pub mod motion;

pub use colors::{ThemeColors, ThemeMode};

use crate::windows::window::animations_enabled;
use egui::{Color32, Context, CornerRadius, Shadow, Stroke, Visuals};

pub fn apply_theme(ctx: &Context, colors: &ThemeColors) {
    let (theme, mut visuals) = if colors.is_dark {
        (egui::Theme::Dark, Visuals::dark())
    } else {
        (egui::Theme::Light, Visuals::light())
    };

    let radius = CornerRadius::same(metrics::CONTROL_RADIUS);
    visuals.override_text_color = Some(colors.text);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = colors.menu_bg;
    visuals.window_stroke = Stroke::new(1.0, colors.menu_border);
    visuals.window_corner_radius = CornerRadius::same(metrics::MENU_RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(metrics::MENU_RADIUS);
    visuals.popup_shadow = Shadow {
        offset: [0, 8],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if colors.is_dark { 70 } else { 36 }),
    };
    visuals.window_shadow = visuals.popup_shadow;
    visuals.extreme_bg_color = Color32::TRANSPARENT;
    visuals.selection.bg_fill = colors.text_selection;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.text_cursor.stroke = Stroke::new(1.0, colors.text);

    let widgets = &mut visuals.widgets;
    for (widget, fill) in [
        (&mut widgets.noninteractive, Color32::TRANSPARENT),
        (&mut widgets.inactive, colors.scroll_thumb),
        (&mut widgets.hovered, colors.scroll_thumb),
        (&mut widgets.active, colors.scroll_thumb),
        (&mut widgets.open, colors.hover),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = Color32::TRANSPARENT;
        widget.bg_stroke = Stroke::NONE;
        widget.fg_stroke = Stroke::new(1.0, colors.text);
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.divider);

    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, visuals);

    let mut style = (*ctx.style_of(theme)).clone();
    style.animation_time = if animations_enabled() {
        motion::STANDARD
    } else {
        0.0
    };
    style.interaction.tooltip_delay = 0.5;
    style.interaction.selectable_labels = false;
    let spacing = &mut style.spacing;
    spacing.item_spacing = egui::Vec2::ZERO;
    spacing.menu_margin = egui::Margin::same(4);
    // Thin overlay scroll bars that grow when the pointer comes close.
    let scroll = &mut spacing.scroll;
    scroll.floating = true;
    scroll.bar_width = 8.0;
    scroll.floating_width = 2.0;
    scroll.floating_allocated_width = 0.0;
    scroll.handle_min_length = 32.0;
    scroll.bar_inner_margin = 2.0;
    scroll.bar_outer_margin = 2.0;
    scroll.foreground_color = false;
    scroll.dormant_background_opacity = 0.0;
    scroll.active_background_opacity = 0.0;
    scroll.interact_background_opacity = 0.0;
    scroll.dormant_handle_opacity = 0.7;
    scroll.active_handle_opacity = 0.8;
    scroll.interact_handle_opacity = 1.0;
    ctx.set_style_of(theme, style);
}
