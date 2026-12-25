//! The classic shell context menu ("Show more options") with every installed extension.

use super::com::{item_context_menu, shell_item, wide};
use super::recycle_bin;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    BHID_SFViewObject, CMF_CANRENAME, CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu, IContextMenu2, IContextMenu3,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, HMENU, SW_SHOWNORMAL, SetForegroundWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
};
use windows::core::{Interface, PCSTR, PCWSTR, PSTR, Result};

const FIRST_COMMAND: u32 = 1;
const LAST_COMMAND: u32 = 0x7FFF;
const CMIC_MASK_UNICODE: u32 = 0x4000;
const CMIC_MASK_PTINVOKE: u32 = 0x2000_0000;

thread_local! {
    /// The menu that is open right now. Its extensions draw themselves through our window.
    static OPEN_MENU: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

/// Let shell extensions build and draw their submenus while the menu is open.
pub fn forward_menu_message(msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if !matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        return None;
    }
    let menu = OPEN_MENU.with(|m| m.borrow().clone())?;
    unsafe {
        if let Ok(menu3) = menu.cast::<IContextMenu3>() {
            let mut result = LRESULT(0);
            menu3
                .HandleMenuMsg2(msg, wparam, lparam, Some(&mut result))
                .ok()?;
            return Some(result);
        }
        menu.cast::<IContextMenu2>()
            .ok()?
            .HandleMenuMsg(msg, wparam, lparam)
            .ok()?;
        Some(LRESULT(0))
    }
}

struct PopupMenu(HMENU);

impl PopupMenu {
    fn query(menu: &IContextMenu, flags: u32) -> Result<Self> {
        unsafe {
            let popup = Self(CreatePopupMenu()?);
            menu.QueryContextMenu(popup.0, 0, FIRST_COMMAND, LAST_COMMAND, flags)
                .ok()?;
            Ok(popup)
        }
    }
}

impl Drop for PopupMenu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

/// Run a shell verb such as "properties" or "pintohome" on an item's context menu.
pub fn invoke_verb(menu: &IContextMenu, hwnd: isize, verb: &str) -> Result<()> {
    let _popup = PopupMenu::query(menu, CMF_NORMAL)?;
    let ansi: Vec<u8> = verb.bytes().chain(std::iter::once(0)).collect();
    let verb = wide(verb);
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_UNICODE,
        hwnd: HWND(hwnd as *mut _),
        lpVerb: PCSTR(ansi.as_ptr()),
        lpVerbW: PCWSTR(verb.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { menu.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>()) }
}

fn menu_of(paths: &[PathBuf]) -> Result<IContextMenu> {
    if paths.iter().any(|p| recycle_bin::is_stored(p)) {
        recycle_bin::context_menu(paths)
    } else {
        item_context_menu(paths)
    }
}

/// Run a shell verb on files or folders.
pub fn invoke_on(paths: &[PathBuf], hwnd: isize, verb: &str) -> Result<()> {
    invoke_verb(&menu_of(paths)?, hwnd, verb)
}

fn command_verb(menu: &IContextMenu, command: u32) -> String {
    let mut buf = [0u16; 128];
    let read = unsafe {
        menu.GetCommandString(
            command as usize,
            GCS_VERBW,
            None,
            PSTR(buf.as_mut_ptr().cast()),
            buf.len() as u32,
        )
    };
    if read.is_err() {
        return String::new();
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&buf[..len]).to_ascii_lowercase()
}

/// Show the native menu for `paths`, or for the background of `folder` if there are none.
///
/// Must run on the window's thread, outside of a frame. Commands that need Mica itself, such
/// as "rename" and opening a folder, are not run: their verb is returned instead.
pub fn show(hwnd: isize, folder: &Path, paths: &[PathBuf], x: i32, y: i32) -> Option<String> {
    let window = HWND(hwnd as *mut _);
    let menu: IContextMenu = if paths.is_empty() {
        unsafe {
            shell_item(folder)
                .ok()?
                .BindToHandler(None, &BHID_SFViewObject)
                .ok()?
        }
    } else {
        menu_of(paths).ok()?
    };
    let flags = if paths.is_empty() {
        CMF_NORMAL
    } else {
        CMF_EXPLORE | CMF_CANRENAME
    };
    let popup = PopupMenu::query(&menu, flags).ok()?;

    OPEN_MENU.with(|m| *m.borrow_mut() = Some(menu.clone()));
    let command = unsafe {
        let _ = SetForegroundWindow(window);
        TrackPopupMenuEx(
            popup.0,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            x,
            y,
            window,
            None,
        )
    };
    OPEN_MENU.with(|m| *m.borrow_mut() = None);
    let command = (command.0 as u32).checked_sub(FIRST_COMMAND)?;

    let verb = command_verb(&menu, command);
    let opens_folder =
        matches!(verb.as_str(), "open" | "explore") && paths.len() == 1 && paths[0].is_dir();
    // Windows would not ask before deleting something from the Recycle Bin.
    let is_final = verb == "delete" && paths.iter().any(|p| recycle_bin::is_stored(p));
    if verb == "rename" || opens_folder || is_final {
        return Some(verb);
    }

    let directory = wide(folder);
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd: window,
        // A command number is passed in place of the string.
        lpVerb: PCSTR(command as usize as *const u8),
        lpVerbW: PCWSTR(command as usize as *const u16),
        lpDirectoryW: PCWSTR(directory.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: POINT { x, y },
        ..Default::default()
    };
    unsafe {
        let _ = menu.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>());
    }
    None
}
