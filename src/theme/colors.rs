use crate::theme::motion;
use crate::windows::dwm::BackdropMode;
use crate::windows::registry::{system_accent, system_uses_light_theme};
use egui::Color32;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Auto,
    Dark,
    Light,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Use system setting",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }
}

/// Every colour in the window.
///
/// The surfaces are thin tints over the frosted glass that Windows draws behind the window.
/// Without glass they are opaque and match File Explorer's own colours.
#[derive(Debug, Clone, Copy)]
pub struct ThemeColors {
    pub is_dark: bool,

    /// Darkens the title bar around the active tab.
    pub titlebar_shade: Color32,
    /// The active tab and the navigation bar, which form one shape.
    pub nav_bg: Color32,
    pub command_bar_bg: Color32,
    pub content_bg: Color32,
    pub sidebar_bg: Color32,
    pub status_bar_bg: Color32,

    pub input_bg: Color32,
    pub input_hover_bg: Color32,
    pub input_focus_bg: Color32,
    pub input_border: Color32,

    pub text: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub divider: Color32,
    pub accent: Color32,
    pub on_accent: Color32,

    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    pub selected_hover: Color32,

    pub card_bg: Color32,
    pub menu_bg: Color32,
    pub menu_border: Color32,
    pub menu_hover: Color32,
    pub text_selection: Color32,

    pub drive_track: Color32,
    pub drive_full: Color32,
    pub marquee_fill: Color32,
    pub marquee_border: Color32,
    pub scroll_thumb: Color32,
}

pub const CLOSE_RED: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);

fn tint(rgb: u32, alpha: f32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, (alpha * 255.0).round() as u8)
}

impl ThemeColors {
    fn dark(glass: bool, accent: Color32) -> Self {
        let layer = |rgb: u32, alpha: f32| tint(rgb, if glass { alpha } else { 1.0 });
        Self {
            is_dark: true,
            titlebar_shade: tint(0x000000, 0.29),
            nav_bg: if glass {
                tint(0xFFFFFF, 0.075)
            } else {
                tint(0x2D2D2D, 1.0)
            },
            command_bar_bg: layer(0x191919, 0.58),
            content_bg: layer(0x191919, 0.72),
            sidebar_bg: layer(0x191919, 0.46),
            status_bar_bg: layer(0x1C1C1C, 0.58),

            input_bg: tint(0xFFFFFF, 0.06),
            input_hover_bg: tint(0xFFFFFF, 0.085),
            input_focus_bg: layer(0x1F1F1F, 0.85),
            input_border: tint(0xFFFFFF, 0.07),

            text: Color32::WHITE,
            text_secondary: tint(0xFFFFFF, 0.77),
            text_disabled: tint(0xFFFFFF, 0.36),
            divider: tint(0xFFFFFF, 0.10),
            accent,
            on_accent: Color32::BLACK,

            hover: tint(0xFFFFFF, 0.06),
            pressed: tint(0xFFFFFF, 0.04),
            selected: tint(0xFFFFFF, 0.12),
            selected_hover: tint(0xFFFFFF, 0.16),

            card_bg: tint(0xFFFFFF, 0.05),
            menu_bg: tint(0x2C2C2C, 1.0),
            menu_border: tint(0x000000, 0.45),
            menu_hover: tint(0xFFFFFF, 0.06),
            text_selection: tint(0x0078D4, 1.0),

            drive_track: tint(0xFFFFFF, 0.90),
            drive_full: tint(0xDA2626, 1.0),
            marquee_fill: accent.gamma_multiply(0.18),
            marquee_border: accent.gamma_multiply(0.80),
            scroll_thumb: tint(0xFFFFFF, 0.55),
        }
    }

    fn light(glass: bool, accent: Color32) -> Self {
        let layer = |rgb: u32, alpha: f32| tint(rgb, if glass { alpha } else { 1.0 });
        Self {
            is_dark: false,
            titlebar_shade: tint(0x000000, 0.07),
            nav_bg: layer(0xF9F9F9, 0.58),
            command_bar_bg: layer(0xFFFFFF, 0.72),
            content_bg: layer(0xFFFFFF, 0.82),
            sidebar_bg: layer(0xFFFFFF, 0.60),
            status_bar_bg: layer(0xFFFFFF, 0.72),

            input_bg: tint(0xFFFFFF, 0.70),
            input_hover_bg: tint(0xF9F9F9, 0.55),
            input_focus_bg: tint(0xFFFFFF, 0.97),
            input_border: tint(0x000000, 0.06),

            text: tint(0x1A1A1A, 1.0),
            text_secondary: tint(0x000000, 0.61),
            text_disabled: tint(0x000000, 0.36),
            divider: tint(0x000000, 0.08),
            accent,
            on_accent: Color32::WHITE,

            hover: tint(0x000000, 0.035),
            pressed: tint(0x000000, 0.055),
            selected: accent.gamma_multiply(0.18),
            selected_hover: accent.gamma_multiply(0.26),

            card_bg: tint(0x000000, 0.03),
            menu_bg: tint(0xF9F9F9, 1.0),
            menu_border: tint(0x000000, 0.14),
            menu_hover: tint(0x000000, 0.045),
            text_selection: tint(0x0078D4, 1.0),

            drive_track: tint(0xE6E6E6, 1.0),
            drive_full: tint(0xDA2626, 1.0),
            marquee_fill: accent.gamma_multiply(0.18),
            marquee_border: accent.gamma_multiply(0.80),
            scroll_thumb: tint(0x000000, 0.45),
        }
    }

    pub fn resolve(mode: ThemeMode, backdrop: BackdropMode) -> Self {
        let light = match mode {
            ThemeMode::Auto => system_uses_light_theme(),
            ThemeMode::Dark => false,
            ThemeMode::Light => true,
        };
        let (on_dark, on_light) = system_accent().unwrap_or((
            Color32::from_rgb(0x60, 0xCD, 0xFF),
            Color32::from_rgb(0x00, 0x5F, 0xB8),
        ));
        let glass = backdrop.is_translucent();
        if light {
            Self::light(glass, on_light)
        } else {
            Self::dark(glass, on_dark)
        }
    }

    /// Fill for something clickable in its current state.
    pub fn button_fill(&self, response: &egui::Response) -> Color32 {
        self.fill(response, Color32::TRANSPARENT, self.hover)
    }

    /// Fill for a row that can be selected. `hover` goes from 0 to 1.
    pub fn row_fill(&self, selected: bool, hover: f32) -> Color32 {
        if selected {
            motion::mix(self.selected, self.selected_hover, hover)
        } else {
            motion::mix(Color32::TRANSPARENT, self.hover, hover)
        }
    }

    /// The same for a button that also has a fill when nothing happens.
    pub fn fill(&self, response: &egui::Response, rest: Color32, hover: Color32) -> Color32 {
        let hovered = motion::hover(&response.ctx, response.id, response.hovered());
        let is_down = response.is_pointer_button_down_on();
        let pressed = motion::hover(&response.ctx, response.id.with("press"), is_down);
        motion::mix(motion::mix(rest, hover, hovered), self.pressed, pressed)
    }
}
