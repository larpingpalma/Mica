//! The main area: file lists in every layout, Home and This PC.

use crate::app::events::{AppAction, MenuTarget};
use crate::app::state::TabState;
use crate::background::messages::TabId;
use crate::filesystem::metadata::{FileEntry, ViewMode};
use crate::filesystem::places;
use crate::theme::fonts::regular;
use crate::theme::metrics::{COMPACT_ROW_HEIGHT, HEADER_HEIGHT, ROW_HEIGHT, TEXT};
use crate::theme::motion;
use crate::ui::details_view::{self, Column};
use crate::ui::widgets::{describe_selected, elide, interact, push_button, was_pressed};
use crate::ui::{Cx, grid_view, home_view, rename, this_pc_view};
use egui::containers::scroll_area::ScrollSource;
use egui::{
    Align2, CornerRadius, Event, Key, PointerButton, Pos2, Rect, Response, Role, ScrollArea, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Space around the items.
pub const MARGIN: f32 = 16.0;
/// A second click on a name starts renaming once it can no longer be a double click.
const RENAME_DELAY: Duration = Duration::from_millis(550);
const TYPING_PAUSE: Duration = Duration::from_millis(1000);

/// Selecting files by drawing a rectangle.
pub struct Marquee {
    tab: TabId,
    /// Where it started, relative to the content.
    origin: Vec2,
    /// What was already selected and stays selected.
    base: HashSet<PathBuf>,
}

/// What the main area is showing.
#[derive(PartialEq)]
pub struct Shown {
    tab: TabId,
    path: PathBuf,
    searching: bool,
    view_mode: ViewMode,
}

/// Where the items are. All positions are relative to the scrolled content.
pub struct Layout {
    pub count: usize,
    /// Items next to each other, or below each other in the List layout.
    pub per_line: usize,
    pub lines_per_page: usize,
    pub cell: Vec2,
    pub origin: Vec2,
    /// List fills columns first, everything else rows.
    pub down_first: bool,
}

impl Layout {
    fn new(cx: &Cx, tab: &TabState, columns: &[Column], ui: &Ui, size: Vec2) -> Self {
        let count = tab.entries.len();
        let compact = cx.settings.compact_view;
        let row = if compact {
            COMPACT_ROW_HEIGHT
        } else {
            ROW_HEIGHT
        };
        let cell = match tab.view_mode {
            ViewMode::Details => vec2(details_view::total_width(columns), row),
            ViewMode::Content => vec2((size.x - 2.0 * MARGIN).max(200.0), 60.0),
            ViewMode::List => {
                let longest = longest_name(ui, cx, &tab.entries, TEXT);
                vec2((longest + 40.0).clamp(120.0, 420.0), row)
            }
            mode => grid_view::cell_size(mode, compact),
        };
        let origin = match tab.view_mode {
            ViewMode::Details => vec2(MARGIN, 3.0),
            _ => vec2(MARGIN - 4.0, 8.0),
        };
        let down_first = tab.view_mode == ViewMode::List;
        let across = ((size.x - origin.x - 4.0) / cell.x).floor().max(1.0) as usize;
        // Leave room for the horizontal scroll bar.
        let down = ((size.y - origin.y - if down_first { 14.0 } else { 0.0 }) / cell.y)
            .floor()
            .max(1.0) as usize;
        let (per_line, lines_per_page) = match tab.view_mode {
            ViewMode::Details | ViewMode::Content => (1, down),
            ViewMode::List => (down, across),
            _ => (across, down),
        };
        Self {
            count,
            per_line,
            lines_per_page,
            cell,
            origin,
            down_first,
        }
    }

    pub fn rect(&self, index: usize) -> Rect {
        let line = (index / self.per_line) as f32;
        let place = (index % self.per_line) as f32;
        let offset = if self.down_first {
            vec2(line, place)
        } else {
            vec2(place, line)
        };
        Rect::from_min_size((self.origin + offset * self.cell).to_pos2(), self.cell)
    }

    fn lines(&self) -> usize {
        self.count.div_ceil(self.per_line)
    }

    fn size(&self) -> Vec2 {
        let (lines, per_line) = (self.lines() as f32, self.per_line as f32);
        let used = if self.down_first {
            vec2(lines, per_line)
        } else {
            vec2(per_line, lines)
        };
        self.origin + used * self.cell + vec2(8.0, 8.0)
    }

    fn visible(&self, viewport: Rect) -> Range<usize> {
        let (from, to, size, origin) = if self.down_first {
            (
                viewport.left(),
                viewport.right(),
                self.cell.x,
                self.origin.x,
            )
        } else {
            (
                viewport.top(),
                viewport.bottom(),
                self.cell.y,
                self.origin.y,
            )
        };
        let first = ((from - origin) / size).floor().max(0.0) as usize;
        let last = ((to - origin) / size).ceil().max(0.0) as usize;
        (first * self.per_line).min(self.count)..(last * self.per_line).min(self.count)
    }

    /// Where a key moves the focus.
    pub fn step(&self, index: usize, key: Key) -> usize {
        let last = self.count.saturating_sub(1);
        let line = self.per_line as isize;
        let page = line * (self.lines_per_page.max(2) - 1) as isize;
        let (previous, next, line_back, line_on) = if self.down_first {
            (
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            )
        } else {
            (
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
            )
        };
        let is_list = self.per_line == 1 && !self.down_first;
        let delta = match key {
            Key::Home => return 0,
            Key::End => return last,
            Key::PageUp => -page,
            Key::PageDown => page,
            k if k == line_back => -line,
            k if k == line_on => line,
            k if k == previous && !is_list => -1,
            k if k == next && !is_list => 1,
            _ => 0,
        };
        let target = index as isize + delta;
        if target < 0 {
            // Stay in the same column, unless a whole page was skipped.
            if key == Key::PageUp {
                index % self.per_line
            } else {
                index
            }
        } else if target as usize > last {
            // The last line may be shorter than the others.
            if index / self.per_line < last / self.per_line {
                last
            } else {
                index
            }
        } else {
            target as usize
        }
    }
}

/// The width of the longest name. Measures only the names with the most characters.
fn longest_name(ui: &Ui, cx: &Cx, entries: &[FileEntry], size: f32) -> f32 {
    let mut longest: Vec<&FileEntry> = Vec::new();
    let mut limit = 0;
    for entry in entries {
        if entry.name_wide.len() > limit || longest.len() < 6 {
            longest.push(entry);
            if longest.len() > 24 {
                longest.sort_by_key(|e| std::cmp::Reverse(e.name_wide.len()));
                longest.truncate(6);
                limit = longest.last().map_or(0, |e| e.name_wide.len());
            }
        }
    }
    let extensions = cx.settings.show_extensions;
    longest
        .iter()
        .map(|e| {
            let name = e.display_name(extensions);
            crate::ui::widgets::text_width(ui.painter(), name, regular(size))
        })
        .fold(0.0, f32::max)
}

/// How an item is painted.
#[derive(Clone, Copy, Default)]
pub struct ItemState {
    pub selected: bool,
    /// How much the highlight under the mouse shows, from 0 to 1.
    pub hover: f32,
    pub focused: bool,
    pub drop_target: bool,
    pub dimmed: bool,
    /// Leave out the name, because it is being edited.
    pub renaming: bool,
}

/// Where the parts of an item ended up.
pub struct ItemParts {
    /// Dragging from here moves the file. From elsewhere it selects.
    pub grip: Rect,
    pub name: Rect,
    pub elided: bool,
}

pub fn show(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState) {
    let area = ui.max_rect();
    ui.painter()
        .rect_filled(area, CornerRadius::ZERO, cx.colors.content_bg);

    let amount = arrival(ui, cx, tab);
    motion::settle(ui, amount, vec2(0.0, 8.0), |ui| show_content(ui, cx, tab));
}

/// How much of the content is there already, from 0 to 1. A folder that was just opened fades
/// in, but nothing moves when files in it change.
fn arrival(ui: &Ui, cx: &mut Cx, tab: &TabState) -> f32 {
    let shown = Shown {
        tab: tab.id,
        path: tab.path.clone(),
        searching: tab.search_query.is_some(),
        view_mode: tab.view_mode,
    };
    let is_waiting = tab.loading && tab.entries.is_empty();
    let now = ui.input(|i| i.time);
    let since = match &mut cx.state.shown {
        Some((old, since)) if *old == shown => since,
        other => &mut other.insert((shown, None)).1,
    };
    if since.is_none() && !is_waiting {
        *since = Some(now);
    }
    since.map_or(1.0, |since| motion::arrival(ui.ctx(), since))
}

fn show_content(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState) {
    if let Some(error) = tab.error.clone() {
        show_error(ui, cx, &error);
        return;
    }
    if tab.search_query.is_none() {
        if places::is_home(&tab.path) {
            home_view::show(ui, cx, tab);
            return;
        }
        if places::is_this_pc(&tab.path) {
            this_pc_view::show(ui, cx, tab);
            return;
        }
    }
    show_list(ui, cx, tab);
}

fn show_error(ui: &mut Ui, cx: &mut Cx, error: &str) {
    let colors = cx.colors;
    let area = ui.max_rect();
    let width = (area.width() - 64.0).clamp(80.0, 460.0);
    let galley = elide(
        ui.painter(),
        error,
        regular(14.0),
        colors.text,
        width,
        6,
        true,
    );
    let pos = pos2(area.center().x, area.top() + 72.0);
    let bottom = pos.y + galley.size().y;
    ui.painter().galley(pos, galley, colors.text);
    let button = Rect::from_min_size(
        pos2(area.center().x - 60.0, bottom + 20.0),
        vec2(120.0, 32.0),
    );
    ui.scope_builder(UiBuilder::new().max_rect(button), |ui| {
        ui.vertical_centered(|ui| {
            if push_button(ui, "Try again", false, &colors).clicked() {
                cx.act(AppAction::Refresh);
            }
        });
    });
}

fn show_list(ui: &mut Ui, cx: &mut Cx, tab: &mut TabState) {
    let area = ui.max_rect();
    let is_details = tab.view_mode == ViewMode::Details;
    let columns = if is_details {
        details_view::columns(cx.settings, &tab.path, tab.search_query.is_some())
    } else {
        Vec::new()
    };
    let mut list = area;
    if is_details {
        list.min.y += HEADER_HEIGHT;
    }
    if !places::is_virtual(&tab.path) {
        cx.drops.add(area, &tab.path, &tab.folder_name());
    }

    let layout = Layout::new(cx, tab, &columns, ui, list.size());
    if cx.keys {
        handle_keys(ui, cx, tab, &layout);
    }

    let mut scroll = ScrollArea::both()
        .id_salt(("files", tab.id))
        .auto_shrink([false, false])
        .scroll_source(ScrollSource::SCROLL_BAR | ScrollSource::MOUSE_WHEEL);
    if let Some(target) = tab.scroll_target
        && (!tab.loading || target == Vec2::ZERO)
    {
        scroll = scroll.scroll_offset(target);
        tab.scroll_target = None;
    }
    let output = ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
        ui.set_clip_rect(list.intersect(ui.clip_rect()));
        scroll.show_viewport(ui, |ui, viewport| {
            show_items(ui, cx, tab, &layout, &columns, viewport, list);
        })
    });
    tab.scroll = output.inner.state.clamped_offset();

    if is_details {
        let header = Rect::from_min_max(area.min, pos2(area.right(), list.top()));
        details_view::header(ui, cx, tab, &columns, header, tab.scroll.x);
    }
    if tab.entries.is_empty() {
        let message = if tab.loading {
            // Most folders load faster than anyone can read this.
            let patience = Duration::from_millis(400);
            if tab.loading_since.elapsed() < patience {
                ui.ctx().request_repaint_after(patience);
                ""
            } else {
                "Working on it…"
            }
        } else if tab.search_query.is_some() {
            "No items match your search."
        } else {
            "This folder is empty."
        };
        ui.painter().text(
            pos2(list.center().x, list.top() + 22.0),
            Align2::CENTER_CENTER,
            message,
            regular(TEXT),
            cx.colors.text_secondary,
        );
    }
}

fn show_items(
    ui: &mut Ui,
    cx: &mut Cx,
    tab: &mut TabState,
    layout: &Layout,
    columns: &[Column],
    viewport: Rect,
    list: Rect,
) {
    ui.set_min_size(layout.size());
    let origin = ui.min_rect().min.to_vec2();
    let sense = Sense::CLICK | Sense::DRAG;
    let background = interact(ui, list, ("background", tab.id), sense);

    if std::mem::take(&mut tab.scroll_to_focus)
        && let Some(index) = tab.focus_index()
    {
        let mut rect = layout.rect(index).translate(origin);
        if !layout.down_first {
            rect = Rect::from_x_y_ranges(list.x_range(), rect.y_range());
        }
        ui.scroll_to_rect_animation(rect.expand(2.0), None, egui::style::ScrollAnimation::none());
    }

    // Items of a folder that is still loading can change under us, so only use valid ones.
    for index in layout.visible(viewport) {
        let Some(entry) = tab.entries.get(index) else {
            break;
        };
        let rect = layout.rect(index).translate(origin);
        let response = interact(ui, rect, ("item", &entry.path), sense);
        let name = entry.display_name(cx.settings.show_extensions);
        let selected = tab.selected.contains(&entry.path);
        describe_selected(&response, Role::ListItem, selected, name);
        if entry.is_dir && entry.recycled.is_none() {
            cx.drops.add(rect.intersect(list), &entry.path, &entry.name);
        }
        let state = ItemState {
            selected,
            hover: motion::hover(
                ui.ctx(),
                response.id,
                response.hovered() && cx.state.marquee.is_none(),
            ),
            focused: cx.show_focus && tab.focus.as_ref() == Some(&entry.path),
            drop_target: entry.is_dir && cx.is_drop_target(&entry.path),
            dimmed: entry.is_hidden() || cx.cut.contains(&entry.path),
            renaming: tab.rename.as_ref().is_some_and(|r| r.path == entry.path),
        };
        if tab.focus.as_ref() == Some(&entry.path) {
            cx.state.focus_rect = Some(rect);
        }
        let parts = if tab.view_mode == ViewMode::Details {
            details_view::paint_row(ui, cx, entry, state, rect, columns, tab.sort.column)
        } else {
            grid_view::paint_item(ui, cx, entry, state, rect, tab.view_mode)
        };
        if state.renaming {
            rename::show(ui, cx, tab, parts.name, list);
        }
        handle_item(ui, cx, tab, index, &response, &parts, origin);
        if !state.renaming {
            info_tip(cx, &tab.entries[index], response, parts.elided);
        }
    }

    handle_background(cx, tab, &background, origin, ui);
    show_marquee(ui, cx, tab, layout, origin, list);
    start_delayed_rename(ui, cx, tab);
    scroll_while_dragging(ui, cx, list);
}

/// What Explorer shows when the mouse rests on a file.
fn info_tip(cx: &Cx, entry: &FileEntry, response: Response, elided: bool) {
    if cx.drag.is_some() || cx.state.marquee.is_some() {
        return;
    }
    response.on_hover_ui(|ui| {
        let mut lines = Vec::new();
        if elided {
            lines.push(entry.name.clone());
        }
        if let Some(recycled) = &entry.recycled {
            lines.push(format!("Original location: {}", recycled.folder));
            lines.push(format!("Date deleted: {}", recycled.deleted_str));
            lines.push(format!("Size: {}", entry.size_str));
        } else if entry.is_dir {
            lines.push(format!(
                "Date created: {}",
                crate::windows::format::date_time(entry.created)
            ));
        } else {
            lines.push(format!("Type: {}", entry.file_type));
            lines.push(format!("Size: {}", entry.size_str));
            lines.push(format!("Date modified: {}", entry.modified_str));
        }
        ui.set_max_width(420.0);
        ui.label(egui::RichText::new(lines.join("\n")).font(regular(TEXT)));
    });
}

fn handle_item(
    ui: &Ui,
    cx: &mut Cx,
    tab: &mut TabState,
    index: usize,
    response: &Response,
    parts: &ItemParts,
    origin: Vec2,
) {
    let (modifiers, pressed, pointer, press_origin) = ui.input(|i| {
        // The keys at the moment of the click. In a quick Shift+click both may already be up again.
        let at_click = i.events.iter().rev().find_map(|event| match event {
            Event::PointerButton { modifiers, .. } => Some(*modifiers),
            _ => None,
        });
        (
            at_click.unwrap_or(i.modifiers),
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.interact_pos(),
            i.pointer.press_origin(),
        )
    });
    let plain = !modifiers.command && !modifiers.shift;
    let is_down = response.is_pointer_button_down_on();
    let path = tab.entries[index].path.clone();
    let was_selected = tab.selected.contains(&path);
    let on_grip = press_origin.is_some_and(|p| parts.grip.contains(p));

    // A quick click goes down and up again within one frame.
    let clicked = response.clicked();
    if pressed && (is_down || clicked) {
        cx.show_focus = false;
        cx.state.rename_click = None;
        cx.state.drag_handled = false;
        cx.state.pressed_alone = plain && was_selected && tab.selected.len() == 1;
        if modifiers.shift {
            tab.select_range(index, modifiers.command);
        } else if plain && (!was_selected || !on_grip) {
            tab.select_single(index);
        }
    }

    if response.double_clicked() {
        cx.state.rename_click = None;
        if modifiers.command && tab.entries[index].is_dir {
            cx.act(AppAction::OpenInNewTab(path));
        } else if !modifiers.shift {
            cx.act(AppAction::Open(vec![path]));
        }
    } else if response.clicked() {
        if modifiers.command && !modifiers.shift {
            tab.toggle_select(index);
        } else if plain {
            // Also reached without a press, when a screen reader clicks.
            tab.select_single(index);
            let on_name = pointer.is_some_and(|p| parts.name.contains(p));
            if cx.state.pressed_alone && on_name {
                cx.state.rename_click = Some((path, Instant::now()));
                ui.ctx().request_repaint_after(RENAME_DELAY);
            }
        }
    } else if response.middle_clicked() {
        if tab.entries[index].is_dir {
            cx.act(AppAction::OpenInNewTab(path));
        }
    } else if response.secondary_clicked() {
        cx.state.rename_click = None;
        if !was_selected {
            tab.select_single(index);
        }
        if let Some(pos) = pointer {
            cx.act(AppAction::OpenContextMenu {
                pos,
                target: MenuTarget::Selection,
            });
        }
    }

    if response.dragged_by(PointerButton::Primary)
        && !cx.state.drag_handled
        && let (Some(from), Some(to)) = (press_origin, pointer)
        && from.distance(to) > 4.0
    {
        cx.state.drag_handled = true;
        cx.state.rename_click = None;
        if on_grip {
            if !tab.selected.contains(&tab.entries[index].path) {
                tab.toggle_select(index);
            }
            // The picture under the pointer shows the first file.
            let mut paths = tab.selected_paths();
            paths.sort_by_key(|path| *path != tab.entries[index].path);
            cx.act(AppAction::StartDrag(paths));
        } else {
            start_marquee(cx, tab, from - origin, plain);
        }
    }
}

fn start_marquee(cx: &mut Cx, tab: &mut TabState, origin: Pos2, plain: bool) {
    if plain {
        tab.clear_selection();
    }
    cx.state.marquee = Some(Marquee {
        tab: tab.id,
        origin: origin.to_vec2(),
        base: tab.selected.clone(),
    });
}

fn handle_background(
    cx: &mut Cx,
    tab: &mut TabState,
    background: &Response,
    origin: Vec2,
    ui: &Ui,
) {
    let (modifiers, press_origin) = ui.input(|i| (i.modifiers, i.pointer.press_origin()));
    let plain = !modifiers.command && !modifiers.shift;
    if was_pressed(ui, background) {
        cx.state.rename_click = None;
        if plain {
            tab.clear_selection();
        }
    }
    if background.drag_started_by(PointerButton::Primary)
        && let Some(from) = press_origin
    {
        start_marquee(cx, tab, from - origin, plain);
    }
    if background.secondary_clicked()
        && let Some(pos) = background.interact_pointer_pos()
    {
        cx.act(AppAction::OpenContextMenu {
            pos,
            target: MenuTarget::Background,
        });
    }
}

fn show_marquee(
    ui: &Ui,
    cx: &mut Cx,
    tab: &mut TabState,
    layout: &Layout,
    origin: Vec2,
    list: Rect,
) {
    let Some(marquee) = &cx.state.marquee else {
        return;
    };
    let (down, pointer, dt) = ui.input(|i| {
        (
            i.pointer.button_down(PointerButton::Primary),
            i.pointer.latest_pos(),
            i.stable_dt.min(0.1),
        )
    });
    let (Some(pointer), true) = (pointer, down && marquee.tab == tab.id) else {
        cx.state.marquee = None;
        return;
    };
    let rect = Rect::from_two_pos(marquee.origin.to_pos2(), pointer - origin);
    let mut selection = marquee.base.clone();
    let mut last = None;
    // Only look at the lines the rectangle touches.
    for index in layout.visible(rect) {
        if layout.rect(index).shrink(1.0).intersects(rect)
            && let Some(entry) = tab.entries.get(index)
        {
            last = Some(entry.path.clone());
            // With Ctrl held down, the rectangle flips what is inside.
            if marquee.base.contains(&entry.path) {
                selection.remove(&entry.path);
            } else {
                selection.insert(entry.path.clone());
            }
        }
    }
    if last.is_some() && tab.focus.is_none() {
        tab.focus = last;
        tab.anchor = tab.focus.clone();
    }
    tab.set_selection(selection);

    let painter = ui.painter().with_clip_rect(list);
    painter.rect(
        rect.translate(origin),
        2,
        cx.colors.marquee_fill,
        Stroke::new(1.0, cx.colors.marquee_border),
        StrokeKind::Inside,
    );

    let clamped = list.clamp(pointer);
    let outside = clamped - pointer;
    if outside != Vec2::ZERO {
        let speed = |d: f32| (d * 10.0).clamp(-1800.0, 1800.0) * dt;
        ui.scroll_with_delta_animation(
            vec2(speed(outside.x), speed(outside.y)),
            egui::style::ScrollAnimation::none(),
        );
        ui.ctx().request_repaint();
    }
}

fn start_delayed_rename(ui: &Ui, cx: &mut Cx, tab: &TabState) {
    if let Some((path, since)) = &cx.state.rename_click {
        let Some(left) = RENAME_DELAY.checked_sub(since.elapsed()) else {
            if tab.selected.len() == 1 && tab.selected.contains(path) && cx.keys {
                cx.act(AppAction::StartRename);
            }
            cx.state.rename_click = None;
            return;
        };
        ui.ctx().request_repaint_after(left);
    }
}

/// Scroll when files are dragged close to the top or bottom of the list.
fn scroll_while_dragging(ui: &Ui, cx: &Cx, list: Rect) {
    let Some(drag) = &cx.drag else {
        return;
    };
    let pos = pos2(drag.x as f32, drag.y as f32) / ui.ctx().pixels_per_point();
    if !list.contains(pos) {
        return;
    }
    const EDGE: f32 = 28.0;
    let speed = if pos.y < list.top() + EDGE {
        420.0
    } else if pos.y > list.bottom() - EDGE {
        -420.0
    } else {
        return;
    };
    let dt = ui.input(|i| i.stable_dt.min(0.1));
    ui.scroll_with_delta_animation(vec2(0.0, speed * dt), egui::style::ScrollAnimation::none());
    ui.ctx().request_repaint();
}

fn handle_keys(ui: &Ui, cx: &mut Cx, tab: &mut TabState, layout: &Layout) {
    let events = ui.input(|i| i.events.clone());
    for event in events {
        match event {
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if !modifiers.alt => handle_key(cx, tab, layout, key, modifiers),
            Event::Text(text) => {
                let modifiers = ui.input(|i| i.modifiers);
                if !modifiers.command && !modifiers.alt {
                    type_to_select(cx, tab, &text);
                }
            }
            _ => {}
        }
    }
}

fn handle_key(
    cx: &mut Cx,
    tab: &mut TabState,
    layout: &Layout,
    key: Key,
    modifiers: egui::Modifiers,
) {
    match key {
        Key::ArrowUp
        | Key::ArrowDown
        | Key::ArrowLeft
        | Key::ArrowRight
        | Key::Home
        | Key::End
        | Key::PageUp
        | Key::PageDown => {
            if tab.entries.is_empty() {
                return;
            }
            let index = match tab.focus_index() {
                Some(focus) => layout.step(focus, key),
                None if key == Key::End => layout.count - 1,
                None => 0,
            };
            cx.show_focus = true;
            if modifiers.shift {
                tab.select_range(index, modifiers.command);
            } else if modifiers.command {
                tab.move_focus(index);
            } else {
                tab.select_single(index);
            }
            tab.scroll_to_focus = true;
        }
        Key::Enter => {
            let paths = tab.selected_paths();
            if paths.is_empty() {
                return;
            }
            if modifiers.command {
                let folders = tab.selected_entries().filter(|e| e.is_dir);
                let actions: Vec<_> = folders
                    .map(|e| AppAction::OpenInNewTab(e.path.clone()))
                    .collect();
                cx.actions.extend(actions);
            } else {
                cx.act(AppAction::Open(paths));
            }
        }
        // Without Ctrl, Space arrives as text and may be part of a typed name.
        Key::Space if modifiers.command => {
            if let Some(index) = tab.focus_index() {
                tab.toggle_select(index);
            }
        }
        Key::Escape => tab.clear_selection(),
        _ => {}
    }
}

/// Jump to the item whose name starts with the typed letters.
fn type_to_select(cx: &mut Cx, tab: &mut TabState, text: &str) {
    let state = &mut cx.state;
    if state.typed_at.is_none_or(|t| t.elapsed() > TYPING_PAUSE) {
        state.typed.clear();
    }
    if state.typed.is_empty() && text == " " {
        if let Some(index) = tab.focus_index() {
            tab.select_range(index, true);
        }
        return;
    }
    state.typed_at = Some(Instant::now());
    state
        .typed
        .extend(text.chars().flat_map(char::to_lowercase));
    let Some(index) = find_typed(&tab.entries, &state.typed, tab.focus_index()) else {
        return;
    };
    tab.select_single(index);
    tab.scroll_to_focus = true;
}

/// Pressing the same letter again goes to the next match. More letters narrow it down.
pub fn find_typed(entries: &[FileEntry], typed: &str, focus: Option<usize>) -> Option<usize> {
    let mut letters = typed.chars();
    let first = letters.next()?;
    let is_repeated = letters.all(|c| c == first);
    let is_single = typed.chars().count() == 1;
    let start = match focus {
        Some(index) if is_repeated => index + 1,
        Some(index) => index,
        None => 0,
    };
    let find = |prefix: &str, start: usize| {
        let count = entries.len();
        (0..count)
            .map(|offset| (start + offset) % count)
            .find(|&i| starts_with(&entries[i].name, prefix))
    };
    if is_repeated && !is_single {
        // "aa" is either a name that starts like that, or two presses of "a".
        let exact = find(typed, focus.unwrap_or(0));
        return exact.or_else(|| find(&first.to_string(), start));
    }
    find(typed, start)
}

fn starts_with(name: &str, lowercase_prefix: &str) -> bool {
    let mut name = name.chars().flat_map(char::to_lowercase);
    lowercase_prefix.chars().all(|c| name.next() == Some(c))
}
