//! Native window behaviour for Mica's custom title bar.
//!
//! winit's "undecorated" mode turns the whole window rectangle into client area, which loses
//! the drop shadow, the invisible resize borders, Aero Snap and the Snap Layouts flyout. We
//! subclass the window instead and only remove the caption, exactly like File Explorer and
//! Windows Terminal do, then tell Windows which parts of our UI act as the title bar.

use egui::Rect;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CaptionButton {
    Minimize = 1,
    Maximize = 2,
    Close = 3,
}

/// Title bar regions in physical client pixels: `[left, top, right, bottom]`.
#[derive(Default)]
struct Regions {
    caption: Vec<[i32; 4]>,
    buttons: [[i32; 4]; 3],
}

static REGIONS: Mutex<Regions> = Mutex::new(Regions {
    caption: Vec::new(),
    buttons: [[0; 4]; 3],
});
static HOVERED: AtomicU8 = AtomicU8::new(0);
static PRESSED: AtomicU8 = AtomicU8::new(0);
static CAPTION_PRESSED: AtomicBool = AtomicBool::new(false);
static SYSTEM_COLORS_CHANGED: AtomicBool = AtomicBool::new(false);
static KEEP_GLASS_ACTIVE: AtomicBool = AtomicBool::new(true);
static REPAINT: OnceLock<egui::Context> = OnceLock::new();

type Task = Box<dyn FnOnce(isize) + Send>;
static TASKS: Mutex<VecDeque<Task>> = Mutex::new(VecDeque::new());

fn to_px(rect: Rect, ppp: f32) -> [i32; 4] {
    [
        (rect.left() * ppp).round() as i32,
        (rect.top() * ppp).round() as i32,
        (rect.right() * ppp).round() as i32,
        (rect.bottom() * ppp).round() as i32,
    ]
}

fn contains(r: &[i32; 4], x: i32, y: i32) -> bool {
    x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
}

/// Publish where the draggable title bar area and the window buttons are this frame.
pub fn publish_title_bar(ctx: &egui::Context, caption: &[Rect], buttons: [Rect; 3]) {
    let ppp = ctx.pixels_per_point();
    if let Ok(mut regions) = REGIONS.lock() {
        regions.caption.clear();
        regions
            .caption
            .extend(caption.iter().map(|r| to_px(*r, ppp)));
        regions.buttons = buttons.map(|r| to_px(r, ppp));
    }
}

pub fn hovered_button() -> Option<CaptionButton> {
    button_from_u8(HOVERED.load(Ordering::Relaxed))
}

pub fn pressed_button() -> Option<CaptionButton> {
    button_from_u8(PRESSED.load(Ordering::Relaxed))
}

fn button_from_u8(v: u8) -> Option<CaptionButton> {
    match v {
        1 => Some(CaptionButton::Minimize),
        2 => Some(CaptionButton::Maximize),
        3 => Some(CaptionButton::Close),
        _ => None,
    }
}

/// True once after the title bar was pressed. egui never sees those clicks, so open menus
/// need this to know they should close.
pub fn take_caption_pressed() -> bool {
    CAPTION_PRESSED.swap(false, Ordering::Relaxed)
}

/// True once after Windows reported a theme, accent or transparency change.
pub fn take_system_colors_changed() -> bool {
    SYSTEM_COLORS_CHANGED.swap(false, Ordering::Relaxed)
}

/// DWM swaps glass for a flat colour when a window loses focus. Keep it frosted instead.
pub fn set_keep_glass_active(keep: bool) {
    KEEP_GLASS_ACTIVE.store(keep, Ordering::Relaxed);
}

/// Ask for a new frame, from any thread.
/// Whether "Animation effects" is turned on in the settings of Windows.
pub fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    use windows::core::BOOL;
    let mut on = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            Default::default(),
        )
    };
    on.as_bool()
}

pub fn request_repaint() {
    if let Some(ctx) = REPAINT.get() {
        ctx.request_repaint();
    }
}

/// Position of the window in physical screen pixels, independent of maximized state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

mod imp {
    use super::*;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent, VK_LBUTTON,
    };
    use windows::Win32::UI::Shell::{
        ABM_GETSTATE, ABS_AUTOHIDE, APPBARDATA, DefSubclassProc, SHAppBarMessage, SetWindowSubclass,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;

    pub fn hwnd(raw: isize) -> HWND {
        HWND(raw as *mut core::ffi::c_void)
    }

    const WM_RUN_TASK: u32 = WM_APP + 0x4D;

    pub fn post_task_message(raw: isize) {
        unsafe {
            let _ = PostMessageW(Some(hwnd(raw)), WM_RUN_TASK, WPARAM(0), LPARAM(0));
        }
    }

    pub fn install(raw: isize) {
        let hwnd = hwnd(raw);
        unsafe {
            let _ = SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0);
            // Recompute the client area with our WM_NCCALCSIZE handler.
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn placement(raw: isize) -> Option<Placement> {
        let mut wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe {
            let _ = GetWindowPlacement(hwnd(raw), &mut wp);
        }
        let r = wp.rcNormalPosition;
        if r.right <= r.left || r.bottom <= r.top {
            return None;
        }
        let maximized = wp.showCmd == SW_SHOWMAXIMIZED.0 as u32
            || (wp.showCmd == SW_SHOWMINIMIZED.0 as u32
                && (wp.flags & WPF_RESTORETOMAXIMIZED) == WPF_RESTORETOMAXIMIZED);
        Some(Placement {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
            maximized,
        })
    }

    /// Windows moves the window back on screen if the monitor it was on is gone.
    pub fn set_placement(raw: isize, p: Placement) {
        let wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            showCmd: if p.maximized {
                SW_SHOWMAXIMIZED.0 as u32
            } else {
                SW_SHOWNORMAL.0 as u32
            },
            rcNormalPosition: RECT {
                left: p.x,
                top: p.y,
                right: p.x + p.width,
                bottom: p.y + p.height,
            },
            ..Default::default()
        };
        unsafe {
            let _ = SetWindowPlacement(hwnd(raw), &wp);
        }
    }

    fn frame_thickness(hwnd: HWND) -> i32 {
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
        }
    }

    fn hit_code(button: usize) -> LRESULT {
        LRESULT(match button {
            0 => HTMINBUTTON,
            1 => HTMAXBUTTON,
            _ => HTCLOSE,
        } as isize)
    }

    fn button_for_hit(wparam: WPARAM) -> u8 {
        match wparam.0 as u32 {
            HTMINBUTTON => CaptionButton::Minimize as u8,
            HTMAXBUTTON => CaptionButton::Maximize as u8,
            HTCLOSE => CaptionButton::Close as u8,
            _ => 0,
        }
    }

    fn set_hovered(v: u8) {
        if HOVERED.swap(v, Ordering::Relaxed) != v {
            request_repaint();
        }
    }

    pub fn perform(hwnd: HWND, button: u8) {
        unsafe {
            let (msg, wparam) = match button {
                1 => (WM_SYSCOMMAND, SC_MINIMIZE as usize),
                2 if IsZoomed(hwnd).as_bool() => (WM_SYSCOMMAND, SC_RESTORE as usize),
                2 => (WM_SYSCOMMAND, SC_MAXIMIZE as usize),
                3 => (WM_CLOSE, 0),
                _ => return,
            };
            let _ = PostMessageW(Some(hwnd), msg, WPARAM(wparam), LPARAM(0));
        }
    }

    unsafe fn hit_test(hwnd: HWND, lparam: LPARAM) -> Option<LRESULT> {
        let mut pt = POINT {
            x: (lparam.0 & 0xFFFF) as i16 as i32,
            y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
        };
        let mut client = RECT::default();
        unsafe {
            let _ = ScreenToClient(hwnd, &mut pt);
            let _ = GetClientRect(hwnd, &mut client);
        }
        let inside_client = pt.x >= 0 && pt.x < client.right && pt.y >= 0 && pt.y < client.bottom;
        if !inside_client {
            // Left, right and bottom are real (invisible) resize borders.
            return None;
        }

        let regions = REGIONS.lock().ok()?;
        for (i, r) in regions.buttons.iter().enumerate() {
            if contains(r, pt.x, pt.y) {
                return Some(hit_code(i));
            }
        }

        // The top border has no non-client area, so carve it out of our own pixels.
        let resizable = unsafe { !IsZoomed(hwnd).as_bool() };
        if resizable {
            let frame = frame_thickness(hwnd);
            if pt.y < frame / 2 {
                let code = if pt.x < frame {
                    HTTOPLEFT
                } else if pt.x >= client.right - frame {
                    HTTOPRIGHT
                } else {
                    HTTOP
                };
                return Some(LRESULT(code as isize));
            }
        }

        if regions.caption.iter().any(|r| contains(r, pt.x, pt.y)) {
            return Some(LRESULT(HTCAPTION as isize));
        }
        None
    }

    unsafe fn taskbar_autohides() -> bool {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data) };
        (state as u32 & ABS_AUTOHIDE) != 0
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        unsafe {
            if let Some(result) =
                crate::windows::native_menu::forward_menu_message(msg, wparam, lparam)
            {
                return result;
            }

            match msg {
                WM_RUN_TASK => {
                    let task = TASKS.lock().ok().and_then(|mut t| t.pop_front());
                    if let Some(task) = task {
                        task(hwnd.0 as isize);
                        request_repaint();
                    }
                    return LRESULT(0);
                }
                WM_NCCALCSIZE if wparam.0 != 0 => {
                    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                    if (style & WS_THICKFRAME.0) == 0 {
                        // Fullscreen: the client area is the whole window.
                        return LRESULT(0);
                    }
                    let params = lparam.0 as *mut NCCALCSIZE_PARAMS;
                    let top = (*params).rgrc[0].top;
                    DefWindowProcW(hwnd, msg, wparam, lparam);
                    (*params).rgrc[0].top = top;
                    if IsZoomed(hwnd).as_bool() {
                        (*params).rgrc[0].top += frame_thickness(hwnd);
                        if taskbar_autohides() {
                            // Leave one pixel so the hidden taskbar can still be revealed.
                            (*params).rgrc[0].bottom -= 1;
                        }
                    }
                    return LRESULT(0);
                }
                WM_NCHITTEST => {
                    if let Some(hit) = hit_test(hwnd, lparam) {
                        return hit;
                    }
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                WM_NCMOUSEMOVE => {
                    let over = button_for_hit(wparam);
                    set_hovered(over);
                    if over != 0 {
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE | TME_NONCLIENT,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut track);
                    }
                    if GetKeyState(VK_LBUTTON.0 as i32) >= 0
                        && PRESSED.swap(0, Ordering::Relaxed) != 0
                    {
                        request_repaint();
                    }
                }
                WM_NCMOUSELEAVE | WM_MOUSEMOVE => {
                    set_hovered(0);
                }
                WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => {
                    CAPTION_PRESSED.store(true, Ordering::Relaxed);
                    request_repaint();
                    let over = button_for_hit(wparam);
                    if over != 0 {
                        // Handled here so Windows does not draw its classic buttons.
                        PRESSED.store(over, Ordering::Relaxed);
                        return LRESULT(0);
                    }
                }
                WM_NCLBUTTONUP => {
                    let over = button_for_hit(wparam);
                    let pressed = PRESSED.swap(0, Ordering::Relaxed);
                    if over != 0 {
                        if over == pressed {
                            perform(hwnd, over);
                            set_hovered(0);
                        }
                        request_repaint();
                        return LRESULT(0);
                    }
                }
                WM_NCRBUTTONUP if wparam.0 as u32 == HTCAPTION => {
                    CAPTION_PRESSED.store(true, Ordering::Relaxed);
                    show_system_menu(hwnd, lparam);
                    return LRESULT(0);
                }
                WM_NCACTIVATE => {
                    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                    if wparam.0 == 0 && KEEP_GLASS_ACTIVE.load(Ordering::Relaxed) {
                        // winit has seen the real state above; now tell DWM we are still active.
                        DefWindowProcW(hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(-1));
                    }
                    return result;
                }
                WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                    SYSTEM_COLORS_CHANGED.store(true, Ordering::Relaxed);
                    request_repaint();
                }
                _ => {}
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }

    unsafe fn show_system_menu(hwnd: HWND, lparam: LPARAM) {
        unsafe {
            let menu = GetSystemMenu(hwnd, false);
            if menu.is_invalid() {
                return;
            }
            let zoomed = IsZoomed(hwnd).as_bool();
            let set = |id: u32, on: bool| {
                let state = if on { MF_ENABLED } else { MF_GRAYED };
                let _ = EnableMenuItem(menu, id, MF_BYCOMMAND | state);
            };
            set(SC_RESTORE, zoomed);
            set(SC_MOVE, !zoomed);
            set(SC_SIZE, !zoomed);
            set(SC_MAXIMIZE, !zoomed);
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                x,
                y,
                None,
                hwnd,
                None,
            );
            if cmd.0 != 0 {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(cmd.0 as usize), LPARAM(0));
            }
        }
    }
}

/// Take over the window frame. Call once after the window was created.
pub fn install(hwnd: isize, ctx: &egui::Context) {
    let _ = REPAINT.set(ctx.clone());
    imp::install(hwnd);
}

/// Run something on the window's thread between two frames.
///
/// Drags, native menus and dialogs run their own message loop. Inside of a frame that would
/// freeze the window. From here it keeps painting.
pub fn post_task(hwnd: isize, task: impl FnOnce(isize) + Send + 'static) {
    if let Ok(mut tasks) = TASKS.lock() {
        tasks.push_back(Box::new(task));
    }
    imp::post_task_message(hwnd);
}

/// Run the timers that are due. Call before painting.
///
/// Windows sends the last part of a touchpad flick from a timer, and timers wait until there is
/// nothing left to paint. The list would stop when the fingers leave the touchpad, and jump later.
pub fn dispatch_due_timers() {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_QS_POSTMESSAGE, PM_REMOVE, PeekMessageW, WM_TIMER,
    };
    // Never let a runaway timer keep us from painting.
    for _ in 0..16 {
        let mut msg = MSG::default();
        let flags = PM_REMOVE | PM_QS_POSTMESSAGE;
        unsafe {
            if !PeekMessageW(&mut msg, None, WM_TIMER, WM_TIMER, flags).as_bool() {
                break;
            }
            DispatchMessageW(&msg);
        }
    }
}

/// Tell the user why Mica can't start, when there is no window to say it in.
pub fn show_start_error(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{HSTRING, w};
    let text = HSTRING::from(text);
    unsafe {
        MessageBoxW(None, &text, w!("Mica"), MB_OK | MB_ICONERROR);
    }
}

/// Keep handling messages while `busy` returns true. Used when closing during a file copy.
pub fn pump_messages_while(busy: impl Fn() -> bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };
    while busy() {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

/// Convert a position in the window to a position on the screen, both in pixels.
pub fn to_screen(hwnd: isize, x: i32, y: i32) -> (i32, i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let mut point = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(imp::hwnd(hwnd), &mut point);
    }
    (point.x, point.y)
}

/// Where the mouse is in the window, in pixels.
pub fn mouse_position(hwnd: isize) -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT::default();
    unsafe {
        GetCursorPos(&mut point).ok()?;
        let _ = ScreenToClient(imp::hwnd(hwnd), &mut point);
    }
    Some((point.x, point.y))
}

pub fn hide(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    unsafe {
        let _ = ShowWindow(imp::hwnd(hwnd), SW_HIDE);
    }
}

/// Run the action of a window button (used by keyboard and accessibility clicks).
pub fn perform_button(hwnd: isize, button: CaptionButton) {
    imp::perform(imp::hwnd(hwnd), button as u8);
}

pub fn placement(hwnd: isize) -> Option<Placement> {
    imp::placement(hwnd)
}

pub fn set_placement(hwnd: isize, placement: Placement) {
    imp::set_placement(hwnd, placement);
}
