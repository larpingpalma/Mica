//! Keyboard shortcuts, the same ones as in File Explorer.

use crate::app::events::AppAction;
use crate::config::settings::SidePaneMode;
use crate::filesystem::metadata::ViewMode;
use egui::{Context, Event, Key, Modifiers, MouseWheelUnit, PointerButton};

const CTRL: Modifiers = Modifiers::COMMAND;
const ALT: Modifiers = Modifiers::ALT;
const SHIFT: Modifiers = Modifiers::SHIFT;
const NONE: Modifiers = Modifiers::NONE;

/// `in_list` is false while typing or while a menu is open. Then only the shortcuts that
/// mean nothing to a text field work.
pub fn collect(ctx: &Context, in_list: bool) -> Vec<AppAction> {
    let mut actions = Vec::new();
    let ctrl_shift = CTRL | SHIFT;
    ctx.input_mut(|input| {
        // A pattern also matches with more keys held down, so the longer ones come first.
        let mut on = |modifiers: Modifiers, key: Key, action: AppAction| {
            if input.consume_key(modifiers, key) {
                actions.push(action);
            }
        };
        on(ctrl_shift, Key::T, AppAction::ReopenTab);
        on(ctrl_shift, Key::Tab, AppAction::CycleTab(-1));
        on(CTRL, Key::T, AppAction::NewTab);
        on(CTRL, Key::W, AppAction::CloseActiveTab);
        on(CTRL, Key::Tab, AppAction::CycleTab(1));
        on(CTRL, Key::L, AppAction::FocusAddressBar);
        on(ALT, Key::D, AppAction::FocusAddressBar);
        on(NONE, Key::F4, AppAction::FocusAddressBar);
        on(CTRL, Key::F, AppAction::FocusSearch);
        on(CTRL, Key::E, AppAction::FocusSearch);
        on(NONE, Key::F3, AppAction::FocusSearch);
        on(NONE, Key::F5, AppAction::Refresh);
        on(NONE, Key::F11, AppAction::ToggleFullscreen);
        on(ALT, Key::ArrowLeft, AppAction::GoBack(1));
        on(ALT, Key::ArrowRight, AppAction::GoForward(1));
        on(ALT, Key::ArrowUp, AppAction::GoUp);
        on(
            ALT | SHIFT,
            Key::P,
            AppAction::ToggleSidePane(SidePaneMode::Details),
        );
        on(
            ALT,
            Key::P,
            AppAction::ToggleSidePane(SidePaneMode::Preview),
        );
        if !in_list {
            return;
        }

        let numbers = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for (key, mode) in numbers.into_iter().zip(ViewMode::ALL) {
            on(ctrl_shift, key, AppAction::SetViewMode(mode));
        }
        for (index, key) in numbers.into_iter().enumerate() {
            on(CTRL, key, AppAction::SelectTabAt(index));
        }
        on(ctrl_shift, Key::N, AppAction::NewFolder);
        on(ctrl_shift, Key::C, AppAction::CopySelectedPaths);
        on(CTRL, Key::N, AppAction::NewWindowHere);
        on(CTRL, Key::R, AppAction::Refresh);
        on(CTRL, Key::A, AppAction::SelectAll);
        on(CTRL, Key::C, AppAction::Copy);
        on(CTRL, Key::Insert, AppAction::Copy);
        on(CTRL, Key::X, AppAction::Cut);
        on(CTRL, Key::V, AppAction::Paste);
        on(SHIFT, Key::Insert, AppAction::Paste);
        on(CTRL, Key::Z, AppAction::Undo);
        on(CTRL, Key::Y, AppAction::Redo);
        on(CTRL, Key::D, AppAction::Delete { permanent: false });
        on(SHIFT, Key::Delete, AppAction::Delete { permanent: true });
        on(NONE, Key::Delete, AppAction::Delete { permanent: false });
        on(NONE, Key::F2, AppAction::StartRename);
        on(NONE, Key::Backspace, AppAction::GoBack(1));
        on(ALT, Key::Enter, AppAction::ShowSelectedProperties);
        on(SHIFT, Key::F10, AppAction::ShowNativeMenuAtFocus);
    });

    ctx.input(|input| {
        if input.pointer.button_pressed(PointerButton::Extra1) {
            actions.push(AppAction::GoBack(1));
        }
        if input.pointer.button_pressed(PointerButton::Extra2) {
            actions.push(AppAction::GoForward(1));
        }
        for event in &input.events {
            if let Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta,
                modifiers,
                ..
            } = event
                && modifiers.command
                && delta.y != 0.0
            {
                actions.push(AppAction::ZoomView(delta.y.signum() as i32));
            }
        }
    });
    actions
}

/// egui turns the clipboard keys into events for text fields itself, and Mica switches that
/// off to be able to use them for files. This brings them back while a text field is used.
pub fn restore_text_clipboard(events: &mut Vec<Event>) {
    for event in events {
        let Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
        else {
            continue;
        };
        let ctrl = modifiers.command && !modifiers.shift && !modifiers.alt;
        let shift = modifiers.shift && !modifiers.command && !modifiers.alt;
        let replacement = match key {
            Key::C | Key::Insert if ctrl => Event::Copy,
            Key::X if ctrl => Event::Cut,
            Key::Delete if shift => Event::Cut,
            Key::V if ctrl => paste(),
            Key::Insert if shift => paste(),
            _ => continue,
        };
        *event = replacement;
    }
}

fn paste() -> Event {
    let text = crate::windows::clipboard::get_clipboard_text().unwrap_or_default();
    // The text fields of Mica have one line.
    Event::Paste(text.trim_end().replace(['\r', '\n'], " "))
}
