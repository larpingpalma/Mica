//! Windows 11 style menus.

use crate::background::images::ImageCache;
use crate::theme::ThemeColors;
use crate::theme::fonts::regular;
use crate::theme::metrics::{CONTROL_RADIUS, MENU_RADIUS, MENU_ROW_HEIGHT, TEXT};
use crate::ui::icons::Icon;
use crate::ui::widgets::{describe, divider_h, interact, paint_button_fill, text_in_rect};
use crate::windows::shell_image::ImageSource;
use egui::containers::menu::SubMenu;
use egui::{
    Align, Frame, Margin, Popup, PopupCloseBehavior, Rect, Response, Role, Sense, Stroke, Ui, pos2,
    vec2,
};

const ICON_COLUMN: f32 = 40.0;

#[derive(Default)]
pub struct Item<'a> {
    pub label: &'a str,
    pub icon: Option<Icon>,
    pub image: Option<&'a ImageSource>,
    pub shortcut: &'a str,
    pub disabled: bool,
    /// A check mark or, for one choice out of several, a dot.
    pub checked: bool,
    pub radio: bool,
    has_submenu: bool,
}

impl<'a> Item<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            ..Default::default()
        }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn image(mut self, image: Option<&'a ImageSource>) -> Self {
        self.image = image;
        self
    }

    pub fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = shortcut;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.disabled = !enabled;
        self
    }

    pub fn check(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn radio(mut self, chosen: bool) -> Self {
        self.checked = chosen;
        self.radio = true;
        self
    }

    pub fn show(self, ui: &mut Ui, menu: &mut Menu) -> Response {
        let sense = if self.disabled {
            Sense::hover()
        } else {
            Sense::click()
        };
        let size = vec2(ui.available_width(), MENU_ROW_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, sense);
        describe(&response, Role::Button, !self.disabled, self.label);
        let painter = ui.painter();
        let colors = &menu.colors;
        if !self.disabled && (response.hovered() || response.has_focus()) {
            painter.rect_filled(rect, CONTROL_RADIUS, colors.menu_hover);
        }
        let color = if self.disabled {
            colors.text_disabled
        } else {
            colors.text
        };

        let icon_rect = Rect::from_center_size(
            pos2(rect.left() + ICON_COLUMN / 2.0, rect.center().y),
            vec2(16.0, 16.0),
        );
        // Menus with check marks and icons, like "View", show both next to each other.
        let mut text_left = rect.left() + ICON_COLUMN;
        if menu.check_column {
            if self.checked {
                if self.radio {
                    painter.circle_filled(icon_rect.center(), 2.0, color);
                } else {
                    Icon::CHECK.paint_with(painter, icon_rect, 12.0, color, color);
                }
            }
            if let Some(icon) = self.icon {
                let rect = icon_rect.translate(vec2(28.0, 0.0));
                icon.paint(painter, rect, 14.0, colors, !self.disabled);
                text_left += 28.0;
            }
        } else if let Some(image) = self.image {
            menu.images.paint_source(painter, icon_rect, image);
        } else if let Some(icon) = self.icon {
            icon.paint(painter, icon_rect, 14.0, colors, !self.disabled);
        }

        let mut text_right = rect.right() - 12.0;
        if self.has_submenu {
            let center = pos2(rect.right() - 14.0, rect.center().y);
            crate::ui::icons::chevron(painter, center, 9.0, false, colors.text_secondary);
            text_right -= 16.0;
        }
        if !self.shortcut.is_empty() {
            let color = if self.disabled {
                colors.text_disabled
            } else {
                colors.text_secondary
            };
            let area = Rect::from_x_y_ranges(text_left..=text_right, rect.y_range());
            let (used, _) = text_in_rect(
                painter,
                area,
                Align::Max,
                self.shortcut,
                regular(TEXT),
                color,
            );
            text_right = used.left() - 12.0;
        }
        let area = Rect::from_x_y_ranges(text_left..=text_right, rect.y_range());
        text_in_rect(painter, area, Align::Min, self.label, regular(TEXT), color);
        response
    }

    pub fn clicked(self, ui: &mut Ui, menu: &mut Menu) -> bool {
        let clicked = self.show(ui, menu).clicked();
        if clicked {
            ui.close();
        }
        clicked
    }

    pub fn submenu(
        mut self,
        ui: &mut Ui,
        menu: &mut Menu,
        width: f32,
        content: impl FnOnce(&mut Ui, &mut Menu),
    ) {
        self.has_submenu = true;
        let response = self.show(ui, menu);
        let colors = menu.colors;
        SubMenu::new().show(ui, &response, |ui| {
            // egui draws submenus with its own frame, which the theme already styles.
            ui.set_width(width);
            let mut submenu = Menu {
                colors,
                images: &mut *menu.images,
                check_column: false,
            };
            content(ui, &mut submenu);
        });
    }
}

/// State shared by the items of a menu.
pub struct Menu<'a> {
    pub colors: ThemeColors,
    pub images: &'a mut ImageCache,
    /// Reserve the first column for check marks.
    pub check_column: bool,
}

pub fn separator(ui: &mut Ui, colors: &ThemeColors) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
    // Reaches the edges of the menu.
    let painter = ui.painter().with_clip_rect(rect.expand2(vec2(4.0, 0.0)));
    divider_h(
        &painter,
        rect.left() - 4.0..=rect.right() + 4.0,
        rect.center().y,
        colors.divider,
    );
}

fn frame(colors: &ThemeColors, ui_ctx: &egui::Context) -> Frame {
    Frame::NONE
        .fill(colors.menu_bg)
        .stroke(Stroke::new(1.0, colors.menu_border))
        .corner_radius(MENU_RADIUS)
        .inner_margin(Margin::same(4))
        .shadow(ui_ctx.global_style().visuals.popup_shadow)
}

/// Show `popup` as a menu of a fixed width.
pub fn show(
    popup: Popup<'_>,
    width: f32,
    colors: ThemeColors,
    images: &mut ImageCache,
    content: impl FnOnce(&mut Ui, &mut Menu),
) {
    let frame = frame(&colors, popup.ctx());
    popup
        .frame(frame)
        .width(width)
        .gap(4.0)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(width);
            let height = ui.ctx().content_rect().height() - 24.0;
            egui::ScrollArea::vertical()
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut menu = Menu {
                        colors,
                        images,
                        check_column: false,
                    };
                    content(ui, &mut menu);
                });
        });
}

/// The row of captioned icons at the top of a context menu. Text in brackets, such as a
/// shortcut, only shows in the tooltip.
pub fn icon_row(ui: &mut Ui, colors: &ThemeColors, icons: &[(Icon, &str, bool)]) -> Option<usize> {
    const HEIGHT: f32 = 52.0;
    let mut clicked = None;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let width = row.width() / icons.len() as f32;
    for (i, (icon, label, enabled)) in icons.iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(row.left() + i as f32 * width, row.top()),
            vec2(width, HEIGHT),
        );
        let sense = if *enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = interact(ui, rect, *label, sense);
        describe(&response, Role::Button, *enabled, label);
        if *enabled {
            paint_button_fill(ui.painter(), rect, &response, colors);
        }
        let icon_rect = Rect::from_min_size(rect.min, vec2(width, 32.0));
        icon.paint(ui.painter(), icon_rect, 15.0, colors, *enabled);
        let color = if *enabled {
            colors.text
        } else {
            colors.text_disabled
        };
        let caption = label.split(" (").next().unwrap_or_default();
        let area = Rect::from_min_max(pos2(rect.left(), rect.top() + 28.0), rect.max);
        text_in_rect(
            ui.painter(),
            area,
            Align::Center,
            caption,
            regular(TEXT),
            color,
        );
        if response.clicked() {
            clicked = Some(i);
            ui.close();
        }
        response.on_hover_text(*label);
    }
    clicked
}
