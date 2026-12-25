use crate::app::events::{AppAction, MenuTarget};
use crate::app::state::TabState;
use crate::background::messages::TabId;
use crate::filesystem::places;
use crate::theme::ThemeColors;
use crate::theme::colors::CLOSE_RED;
use crate::theme::fonts::regular;
use crate::theme::metrics::{TAB_MAX_WIDTH, TAB_MIN_WIDTH, TAB_RADIUS, TEXT, WINDOW_CONTROL_WIDTH};
use crate::theme::motion;
use crate::ui::Cx;
use crate::ui::icons::Icon;
use crate::ui::widgets::{describe, describe_selected, divider_v, icon_button, text_in_rect};
use crate::windows::window::{self, CaptionButton};
use egui::{
    Align, Color32, CornerRadius, Mesh, Painter, PointerButton, Rect, Role, Sense, Ui, pos2, vec2,
};
use std::time::{Duration, Instant};

const TABS_LEFT: f32 = 8.0;
const TAB_TOP: f32 = 8.0;
const NEW_TAB_SPACE: f32 = 40.0;
/// Some title bar always stays free to drag the window.
const DRAG_SPACE: f32 = 48.0;
const SPRING_OPEN: Duration = Duration::from_millis(600);

pub fn show(ui: &mut Ui, cx: &mut Cx, tabs: &[TabState], active: TabId, hwnd: isize) {
    let bar = ui.max_rect();
    ui.painter()
        .rect_filled(bar, CornerRadius::ZERO, cx.colors.nav_bg);

    let controls_left = bar.right() - WINDOW_CONTROL_WIDTH * 3.0;
    let space = controls_left - bar.left() - TABS_LEFT - NEW_TAB_SPACE - DRAG_SPACE;
    let width = (space / tabs.len() as f32)
        .clamp(24.0, TAB_MAX_WIDTH)
        .floor();
    let place = |index: f32| {
        Rect::from_min_max(
            pos2(
                (bar.left() + TABS_LEFT + index * width).round(),
                bar.top() + TAB_TOP,
            ),
            pos2(
                (bar.left() + TABS_LEFT + (index + 1.0) * width).round(),
                bar.bottom(),
            ),
        )
    };
    // When a tab closes or changes places, the others glide to where they belong.
    let shown: Vec<Rect> = (0_u8..)
        .zip(tabs)
        .map(|(index, tab)| {
            let id = ui.scope_id().with(("tab", tab.id));
            place(motion::glide(ui.ctx(), id, f32::from(index)))
        })
        .collect();
    let active_index = tabs.iter().position(|t| t.id == active).unwrap_or(0);
    paint_shade(
        ui.painter(),
        bar,
        shown[active_index],
        cx.colors.titlebar_shade,
    );

    let clip = Rect::from_min_max(bar.min, pos2(controls_left, bar.bottom()));
    let old_clip = ui.clip_rect();
    ui.set_clip_rect(clip.intersect(old_clip));
    let mut hovered_tab = None;
    for (index, tab) in tabs.iter().enumerate() {
        let rect = shown[index];
        let slot = place(index as f32);
        if show_tab(ui, cx, tab, index, rect, slot, index == active_index) {
            hovered_tab = Some(index);
        }
        spring_open(ui, cx, tab, rect, index == active_index);
    }
    // Thin lines separate tabs, except next to the active or hovered one.
    for (index, rect) in shown.iter().enumerate() {
        let is_special = |i: usize| i == active_index || Some(i) == hovered_tab;
        if !is_special(index) && !(index + 1 < tabs.len() && is_special(index + 1)) {
            divider_v(
                ui.painter(),
                rect.right(),
                rect.top() + 9.0..=rect.top() + 25.0,
                cx.colors.divider,
            );
        }
    }

    // Next to the last tab, also while that one is still on its way.
    let end = place(tabs.len() as f32).left();
    let tabs_right = shown.last().map_or(end, |tab| tab.right().max(end));
    let add_rect = Rect::from_min_size(pos2(tabs_right + 8.0, bar.top() + 12.0), vec2(32.0, 24.0));
    let add = icon_button(
        ui,
        add_rect,
        Icon::ADD,
        12.0,
        true,
        "Add new tab",
        &cx.colors,
    );
    if add.clicked() {
        cx.act(AppAction::NewTab);
    }
    ui.set_clip_rect(old_clip);

    let buttons = window_buttons(ui, bar, &cx.colors, hwnd);
    let caption = [
        Rect::from_min_max(
            pos2(add_rect.right(), bar.top()),
            pos2(controls_left, bar.bottom()),
        ),
        Rect::from_min_max(bar.min, pos2(bar.left() + TABS_LEFT, bar.bottom())),
        Rect::from_min_max(bar.min, pos2(add_rect.right(), bar.top() + TAB_TOP)),
    ];
    window::publish_title_bar(ui.ctx(), &caption, buttons);
}

/// `rect` is where the tab is on screen, and `slot` where it belongs. Returns whether the
/// pointer is over the tab.
fn show_tab(
    ui: &mut Ui,
    cx: &mut Cx,
    tab: &TabState,
    index: usize,
    rect: Rect,
    slot: Rect,
    is_active: bool,
) -> bool {
    let colors = cx.colors;
    let title = tab.title();
    let id = ui.scope_id().with(("tab", tab.id));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    describe_selected(&response, Role::Tab, is_active, &title);

    let hover = motion::hover(ui.ctx(), id, response.hovered());
    if !is_active {
        let radius = CornerRadius {
            nw: TAB_RADIUS,
            ne: TAB_RADIUS,
            sw: 0,
            se: 0,
        };
        ui.painter()
            .rect_filled(rect, radius, colors.row_fill(false, hover));
    }

    let is_narrow = rect.width() < TAB_MIN_WIDTH;
    let center_y = rect.center().y;
    let icon_x = if is_narrow {
        rect.center().x - 8.0
    } else {
        rect.left() + 9.0
    };
    let icon_rect = Rect::from_min_size(pos2(icon_x, center_y - 8.0), vec2(16.0, 16.0));
    let show_close = if is_narrow {
        is_active && response.hovered()
    } else {
        is_active || response.hovered() || rect.width() > 120.0
    };
    if !(is_narrow && show_close) {
        if tab.search_query.is_some() {
            Icon::SEARCH.paint(ui.painter(), icon_rect, 14.0, &colors, true);
        } else {
            let painter = ui.painter().clone();
            cx.paint_place(&painter, icon_rect, &tab.path);
        }
    }

    let mut text_right = rect.right() - 8.0;
    let mut close_clicked = false;
    if show_close {
        let center_x = if is_narrow {
            rect.center().x
        } else {
            rect.right() - 20.0
        };
        let close_rect = Rect::from_center_size(pos2(center_x, center_y), vec2(28.0, 24.0));
        text_right = close_rect.left() - 4.0;
        let close = ui.interact(close_rect, id.with("close"), Sense::click());
        describe(&close, Role::Button, true, &format!("Close tab {title}"));
        crate::ui::widgets::paint_button_fill(ui.painter(), close_rect, &close, &colors);
        Icon::CLOSE.paint(
            ui.painter(),
            close_rect.translate(vec2(0.0, -1.0)),
            9.0,
            &colors,
            true,
        );
        close_clicked = close.clicked();
    }

    let mut is_elided = is_narrow;
    if !is_narrow {
        let area = Rect::from_min_max(
            pos2(rect.left() + 35.0, center_y - 10.0),
            pos2(text_right, center_y + 10.0),
        );
        (_, is_elided) = text_in_rect(
            ui.painter(),
            area,
            Align::Min,
            &title,
            regular(TEXT),
            colors.text,
        );
    }

    if close_clicked || response.middle_clicked() {
        cx.act(AppAction::CloseTab(tab.id));
    } else if response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.button_pressed(PointerButton::Primary))
        || response.clicked()
    {
        if !is_active {
            cx.act(AppAction::SelectTab(tab.id));
        }
    } else if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        cx.act(AppAction::OpenContextMenu {
            pos,
            target: MenuTarget::Tab(tab.id),
        });
    }

    // Dragging a tab over a neighbour swaps them.
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        if pointer.x < slot.left() && index > 0 {
            cx.act(AppAction::ReorderTab {
                from: index,
                to: index - 1,
            });
        } else if pointer.x > slot.right() {
            cx.act(AppAction::ReorderTab {
                from: index,
                to: index + 1,
            });
        }
    }

    let hovered = response.hovered();
    if is_elided || !places::is_virtual(&tab.path) {
        let text = if places::is_virtual(&tab.path) {
            title
        } else {
            tab.path.display().to_string()
        };
        response.on_hover_text(text);
    }
    hovered
}

/// Dragging files over a tab opens it after a moment. They can also be dropped on it directly.
fn spring_open(ui: &Ui, cx: &mut Cx, tab: &TabState, rect: Rect, is_active: bool) {
    if !places::is_virtual(&tab.path) {
        cx.drops.add(rect, &tab.path, &tab.folder_name());
    }
    let ppp = ui.ctx().pixels_per_point();
    let is_over = cx
        .drag
        .as_ref()
        .is_some_and(|d| rect.contains(pos2(d.x as f32, d.y as f32) / ppp));
    match cx.state.tab_hover {
        Some((id, since)) if id == tab.id => {
            if !is_over || is_active {
                cx.state.tab_hover = None;
            } else if since.elapsed() >= SPRING_OPEN {
                cx.state.tab_hover = None;
                cx.act(AppAction::SelectTab(tab.id));
            }
        }
        _ if is_over && !is_active => {
            cx.state.tab_hover = Some((tab.id, Instant::now()));
            ui.ctx().request_repaint_after(SPRING_OPEN);
        }
        _ => {}
    }
}

/// Darken the title bar around the active tab, so the tab and the bar below are one surface.
fn paint_shade(painter: &Painter, bar: Rect, tab: Rect, color: Color32) {
    let radius = f32::from(TAB_RADIUS);
    let tab = tab.intersect(bar);
    let mut mesh = Mesh::default();
    for area in [
        Rect::from_min_max(bar.min, tab.left_bottom()),
        Rect::from_min_max(tab.right_top() - vec2(0.0, tab.top() - bar.top()), bar.max),
        Rect::from_min_max(pos2(tab.left(), bar.top()), tab.right_top()),
    ] {
        mesh.add_colored_rect(area, color);
    }
    // What is left between the tab's round corners and its square outline.
    for (corner, side) in [(tab.left_top(), 1.0), (tab.right_top(), -1.0)] {
        const STEPS: u32 = 8;
        let center = corner + vec2(side * radius, radius);
        let first = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, color);
        for step in 0..=STEPS {
            let angle = step as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
            let direction = vec2(-side * angle.cos(), -angle.sin());
            // Fade out over one pixel for a smooth edge.
            mesh.colored_vertex(center + direction * (radius + 0.5), color);
            mesh.colored_vertex(center + direction * (radius - 0.5), Color32::TRANSPARENT);
            if step > 0 {
                let now = first + 1 + 2 * step;
                mesh.add_triangle(first, now - 2, now);
                mesh.add_triangle(now - 2, now - 1, now);
                mesh.add_triangle(now - 1, now, now + 1);
            }
        }
    }
    painter.add(mesh);
}

fn window_buttons(ui: &Ui, bar: Rect, colors: &ThemeColors, hwnd: isize) -> [Rect; 3] {
    let is_maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    let hovered = window::hovered_button();
    let pressed = window::pressed_button();
    let buttons = [
        (CaptionButton::Minimize, Icon::MINIMIZE, "Minimize"),
        if is_maximized {
            (CaptionButton::Maximize, Icon::RESTORE, "Restore")
        } else {
            (CaptionButton::Maximize, Icon::MAXIMIZE, "Maximize")
        },
        (CaptionButton::Close, Icon::CLOSE, "Close"),
    ];
    let mut index = 0.0;
    buttons.map(|(button, icon, label)| {
        let rect = Rect::from_min_size(
            pos2(
                bar.right() - (3.0 - index) * WINDOW_CONTROL_WIDTH,
                bar.top(),
            ),
            vec2(WINDOW_CONTROL_WIDTH, 32.0),
        );
        index += 1.0;

        // Windows handles the mouse here. This is for screen readers.
        let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
        describe(&response, Role::Button, true, label);
        if response.clicked() {
            window::perform_button(hwnd, button);
        }

        let is_hovered = hovered == Some(button);
        let is_pressed = is_hovered && pressed == Some(button);
        let is_close = button == CaptionButton::Close;
        let fill = match (is_close, is_pressed) {
            (true, true) => CLOSE_RED.gamma_multiply(0.9),
            (true, false) => CLOSE_RED,
            (false, true) => colors.pressed,
            (false, false) => colors.hover,
        };
        let hover = motion::hover(ui.ctx(), response.id, is_hovered);
        let fill = motion::mix(Color32::TRANSPARENT, fill, hover);
        ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
        let glyph = if is_close {
            motion::mix(colors.text, Color32::WHITE, hover)
        } else {
            colors.text
        };
        icon.paint_with(ui.painter(), rect, 10.0, glyph, glyph);
        rect
    })
}
