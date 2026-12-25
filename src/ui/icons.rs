//! Symbols: glyphs from the Windows icon font, and Explorer's two-tone command icons, which
//! are not part of any font and are drawn here.

use crate::theme::ThemeColors;
use crate::theme::fonts::icon_font;
use egui::epaint::TextShape;
use egui::epaint::{CornerRadius, QuadraticBezierShape, StrokeKind};
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Glyph(char),
    New,
    Cut,
    Copy,
    Paste,
    Rename,
    Share,
    Delete,
    Sort,
    View,
    DetailsPane,
    PreviewPane,
    /// Miniatures of the layouts in the View menu.
    LayoutIcons(u8),
    LayoutSmall,
    LayoutList,
    LayoutDetails,
    LayoutTiles,
    /// The two layout buttons in the status bar.
    StatusDetails,
    StatusLarge,
    LayoutContent,
}

impl Icon {
    pub const BACK: Self = Self::Glyph('\u{E72B}');
    pub const FORWARD: Self = Self::Glyph('\u{E72A}');
    pub const UP: Self = Self::Glyph('\u{E74A}');
    pub const REFRESH: Self = Self::Glyph('\u{E72C}');
    pub const STOP: Self = Self::Glyph('\u{E711}');
    pub const CLOSE: Self = Self::Glyph('\u{E8BB}');
    pub const MINIMIZE: Self = Self::Glyph('\u{E921}');
    pub const MAXIMIZE: Self = Self::Glyph('\u{E922}');
    pub const RESTORE: Self = Self::Glyph('\u{E923}');
    pub const ADD: Self = Self::Glyph('\u{E710}');
    pub const MORE: Self = Self::Glyph('\u{E712}');
    pub const SEARCH: Self = Self::Glyph('\u{E721}');
    pub const PIN: Self = Self::Glyph('\u{E718}');
    pub const PINNED: Self = Self::Glyph('\u{E842}');
    pub const THIS_PC: Self = Self::Glyph('\u{E7F4}');
    pub const HOME: Self = Self::Glyph('\u{E80F}');
    pub const NETWORK: Self = Self::Glyph('\u{E968}');
    pub const UNPIN: Self = Self::Glyph('\u{E77A}');
    pub const CHEVRON_RIGHT: Self = Self::Glyph('\u{E76C}');
    pub const CHEVRON_DOWN: Self = Self::Glyph('\u{E70D}');
    pub const CHEVRON_UP: Self = Self::Glyph('\u{E70E}');
    pub const CHECK: Self = Self::Glyph('\u{E73E}');
    pub const FOLDER: Self = Self::Glyph('\u{E8B7}');
    pub const OPEN: Self = Self::Glyph('\u{E8E5}');
    pub const OPEN_WITH: Self = Self::Glyph('\u{E7AC}');
    pub const NEW_TAB: Self = Self::Glyph('\u{E8A7}');
    pub const NEW_WINDOW: Self = Self::Glyph('\u{E78B}');
    pub const TERMINAL: Self = Self::Glyph('\u{E756}');
    pub const COPY_PATH: Self = Self::Glyph('\u{E8C8}');
    pub const PROPERTIES: Self = Self::Glyph('\u{E90F}');
    pub const SHORTCUT: Self = Self::Glyph('\u{E71B}');
    pub const UNDO: Self = Self::Glyph('\u{E7A7}');
    pub const REDO: Self = Self::Glyph('\u{E7A6}');
    pub const SELECT_ALL: Self = Self::Glyph('\u{E8B3}');
    pub const MORE_OPTIONS: Self = Self::Glyph('\u{E8A7}');
    pub const THEME: Self = Self::Glyph('\u{E790}');
    pub const RECYCLE_BIN: Self = Self::Glyph('\u{E74D}');
    pub const EXPLORER: Self = Self::Glyph('\u{EC50}');

    /// Paint centred in `rect`. Glyphs are `size` points tall, and sharpest at 16. Drawn icons
    /// always are 16, so their lines fall on whole pixels.
    pub fn paint(self, painter: &Painter, rect: Rect, size: f32, colors: &ThemeColors, on: bool) {
        let (fg, accent) = if on {
            (colors.text, colors.accent)
        } else {
            (colors.text_disabled, colors.accent.gamma_multiply(0.4))
        };
        self.paint_with(painter, rect, size, fg, accent);
    }

    pub fn paint_with(
        self,
        painter: &Painter,
        rect: Rect,
        size: f32,
        fg: Color32,
        accent: Color32,
    ) {
        if let Self::Glyph(glyph) = self {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                glyph,
                icon_font(size),
                fg,
            );
            return;
        }
        let ppp = painter.pixels_per_point();
        let side = (16.0 * ppp).round() / ppp;
        let corner = ((rect.center() - vec2(side, side) / 2.0).to_vec2() * ppp).round() / ppp;
        let pen = Pen {
            painter,
            origin: corner.to_pos2(),
            unit: side / 16.0,
        };
        self.draw(&pen, fg, accent);
    }

    /// Everything here is on a 16 by 16 grid.
    fn draw(self, pen: &Pen, fg: Color32, accent: Color32) {
        match self {
            Self::Glyph(_) => {}
            Self::New => {
                // Lines are sharpest in the middle of a pixel.
                pen.circle((7.5, 7.5), 7.0, fg);
                pen.path(&[(7.5, 4.0), (7.5, 11.0)], accent);
                pen.path(&[(4.0, 7.5), (11.0, 7.5)], accent);
            }
            Self::Cut => {
                pen.path(&[(5.4, 10.6), (11.2, 1.5)], fg);
                pen.path(&[(10.6, 10.6), (4.8, 1.5)], fg);
                pen.circle((4.3, 12.3), 2.0, accent);
                pen.circle((11.7, 12.3), 2.0, accent);
            }
            Self::Copy => {
                pen.path(
                    &[
                        (3.6, 4.5),
                        (2.4, 4.5),
                        (1.0, 6.0),
                        (1.0, 13.0),
                        (2.5, 14.5),
                        (9.0, 14.5),
                        (10.4, 13.2),
                    ],
                    fg,
                );
                pen.rect((5.5, 1.5), (14.5, 12.0), 2.0, accent);
            }
            Self::Paste => {
                pen.path(
                    &[
                        (5.0, 2.5),
                        (3.5, 2.5),
                        (2.5, 3.5),
                        (2.5, 13.5),
                        (3.5, 14.5),
                        (5.8, 14.5),
                    ],
                    fg,
                );
                pen.path(&[(10.0, 2.5), (11.5, 2.5), (12.5, 3.5), (12.5, 4.8)], fg);
                pen.rect((5.0, 1.5), (10.0, 3.7), 1.0, fg);
                pen.rect((7.5, 6.5), (13.5, 14.5), 1.5, accent);
            }
            Self::Rename => {
                pen.path(
                    &[
                        (8.6, 3.5),
                        (3.3, 3.5),
                        (1.5, 5.3),
                        (1.5, 10.7),
                        (3.3, 12.5),
                        (8.6, 12.5),
                    ],
                    fg,
                );
                pen.path(&[(13.0, 3.6), (14.5, 5.3), (14.5, 10.7), (13.0, 12.4)], fg);
                pen.path(&[(10.8, 1.5), (10.8, 14.5)], accent);
                pen.path(&[(9.2, 1.5), (12.4, 1.5)], accent);
                pen.path(&[(9.2, 14.5), (12.4, 14.5)], accent);
                pen.path(&[(3.6, 10.3), (5.7, 5.4), (7.8, 10.3)], accent);
                pen.path(&[(4.4, 8.8), (7.0, 8.8)], accent);
            }
            Self::Share => {
                pen.path(
                    &[
                        (6.0, 3.5),
                        (3.5, 3.5),
                        (2.0, 5.0),
                        (2.0, 12.5),
                        (3.5, 14.0),
                        (11.0, 14.0),
                        (12.5, 12.5),
                        (12.5, 11.0),
                    ],
                    fg,
                );
                pen.path(
                    &[(9.8, 3.9), (9.8, 1.8), (14.4, 5.5), (9.8, 9.2), (9.8, 7.1)],
                    accent,
                );
                pen.curve((9.8, 3.9), (5.6, 4.0), (4.8, 10.2), accent);
                pen.curve((9.8, 7.1), (6.6, 7.0), (4.8, 10.2), accent);
            }
            Self::Delete => {
                pen.path(&[(1.8, 3.8), (14.2, 3.8)], fg);
                pen.path(
                    &[
                        (6.0, 3.6),
                        (6.3, 2.3),
                        (7.2, 1.6),
                        (8.8, 1.6),
                        (9.7, 2.3),
                        (10.0, 3.6),
                    ],
                    fg,
                );
                pen.path(
                    &[
                        (3.3, 4.0),
                        (4.2, 13.2),
                        (5.3, 14.4),
                        (10.7, 14.4),
                        (11.8, 13.2),
                        (12.7, 4.0),
                    ],
                    fg,
                );
                pen.path(&[(6.7, 6.8), (6.9, 11.4)], fg);
                pen.path(&[(9.3, 6.8), (9.1, 11.4)], fg);
            }
            Self::Sort => {
                pen.path(&[(4.8, 13.5), (4.8, 2.6)], fg);
                pen.path(&[(1.8, 5.6), (4.8, 2.6), (7.8, 5.6)], fg);
                pen.path(&[(11.2, 2.5), (11.2, 13.4)], accent);
                pen.path(&[(8.2, 10.4), (11.2, 13.4), (14.2, 10.4)], accent);
            }
            Self::View => {
                for y in [3.5, 6.5, 9.5, 12.5] {
                    pen.path(&[(0.5, y), (15.5, y)], fg);
                }
            }
            Self::DetailsPane | Self::PreviewPane => {
                pen.rect((1.5, 2.5), (14.5, 13.5), 2.0, fg);
                pen.path(&[(9.5, 2.5), (9.5, 13.5)], fg);
                if self == Self::DetailsPane {
                    pen.path(&[(11.0, 6.0), (13.0, 6.0)], accent);
                    pen.path(&[(11.0, 8.5), (13.0, 8.5)], accent);
                } else {
                    pen.fill((10.8, 5.0), (13.2, 11.0), accent);
                }
            }
            Self::LayoutIcons(size) => {
                let inset = f32::from(size.min(3)) * 1.4;
                pen.rect(
                    (1.5 + inset, 1.5 + inset * 0.8),
                    (14.5 - inset, 11.5 - inset),
                    1.0,
                    fg,
                );
                pen.path(&[(4.5, 14.0), (11.5, 14.0)], fg);
            }
            Self::LayoutSmall => {
                for y in [3.5, 8.0, 12.5] {
                    for x in [2.0, 9.0] {
                        pen.fill((x, y - 1.0), (x + 2.0, y + 1.0), fg);
                        pen.path(&[(x + 3.2, y), (x + 5.2, y)], fg);
                    }
                }
            }
            Self::LayoutList | Self::LayoutDetails => {
                for y in [3.5, 6.5, 9.5, 12.5] {
                    pen.dot((2.2, y), fg);
                    let right = if self == Self::LayoutList { 9.5 } else { 14.5 };
                    pen.path(&[(4.6, y), (right, y)], fg);
                }
            }
            Self::StatusDetails => {
                pen.panel(fg);
                for y in [3.5, 6.5, 9.5, 12.5] {
                    pen.path(&[(2.0, y), (14.0, y)], accent);
                }
            }
            Self::StatusLarge => {
                pen.panel(fg);
                pen.fill((2.0, 2.0), (14.0, 11.0), accent);
                pen.fill((3.0, 3.0), (13.0, 10.0), Color32::WHITE);
                pen.path(&[(2.0, 13.0), (14.0, 13.0)], accent);
            }
            Self::LayoutTiles => {
                for (x, y) in [(1.5, 2.5), (8.5, 2.5), (1.5, 8.5), (8.5, 8.5)] {
                    pen.rect((x, y), (x + 5.0, y + 5.0), 1.0, fg);
                }
            }
            Self::LayoutContent => {
                for y in [2.5, 9.0] {
                    pen.rect((1.5, y), (5.5, y + 4.0), 1.0, fg);
                    pen.path(&[(7.5, y + 0.8), (14.5, y + 0.8)], fg);
                    pen.path(&[(7.5, y + 3.2), (12.0, y + 3.2)], fg);
                }
            }
        }
    }
}

struct Pen<'a> {
    painter: &'a Painter,
    origin: Pos2,
    unit: f32,
}

type P = (f32, f32);

impl Pen<'_> {
    fn at(&self, (x, y): P) -> Pos2 {
        self.origin + vec2(x, y) * self.unit
    }

    fn stroke(&self, color: Color32) -> Stroke {
        Stroke::new((1.05 * self.unit).max(1.0), color)
    }

    fn path(&self, points: &[P], color: Color32) {
        let points = points.iter().map(|p| self.at(*p)).collect();
        self.painter.line(points, self.stroke(color));
    }

    fn circle(&self, center: P, radius: f32, color: Color32) {
        self.painter
            .circle_stroke(self.at(center), radius * self.unit, self.stroke(color));
    }

    fn dot(&self, center: P, color: Color32) {
        self.painter
            .circle_filled(self.at(center), 0.9 * self.unit, color);
    }

    fn rect(&self, min: P, max: P, radius: f32, color: Color32) {
        self.painter.rect_stroke(
            Rect::from_min_max(self.at(min), self.at(max)),
            CornerRadius::same((radius * self.unit).round() as u8),
            self.stroke(color),
            StrokeKind::Middle,
        );
    }

    fn fill(&self, min: P, max: P, color: Color32) {
        let rect = Rect::from_min_max(self.at(min), self.at(max));
        self.painter.rect_filled(rect, CornerRadius::ZERO, color);
    }

    /// A filled square with round corners.
    fn panel(&self, color: Color32) {
        let rect = Rect::from_min_max(self.at((0.0, 0.0)), self.at((16.0, 16.0)));
        self.painter.rect_filled(rect, CornerRadius::same(2), color);
    }

    fn curve(&self, from: P, control: P, to: P, color: Color32) {
        self.painter.add(QuadraticBezierShape::from_points_stroke(
            [self.at(from), self.at(control), self.at(to)],
            false,
            Color32::TRANSPARENT,
            self.stroke(color),
        ));
    }
}

/// The arrow beside menus, folders in the sidebar and folders in the address bar.
/// It points to the right at 0 and down at 1.
pub fn chevron(painter: &Painter, center: Pos2, size: f32, open: f32, color: Color32) {
    if open > 0.0
        && open < 1.0
        && let Icon::Glyph(glyph) = Icon::CHEVRON_RIGHT
    {
        let galley = painter.layout_no_wrap(glyph.to_string(), icon_font(size), color);
        let corner = center - galley.size() / 2.0;
        let angle = open * std::f32::consts::FRAC_PI_2;
        let text = TextShape::new(corner, galley, color);
        painter.add(text.with_angle_and_anchor(angle, Align2::CENTER_CENTER));
        return;
    }
    let icon = if open > 0.0 {
        Icon::CHEVRON_DOWN
    } else {
        Icon::CHEVRON_RIGHT
    };
    let rect = Rect::from_center_size(pos2(center.x, center.y), vec2(12.0, 12.0));
    icon.paint_with(painter, rect, size, color, color);
}
