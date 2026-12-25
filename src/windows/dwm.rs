use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BackdropMode {
    #[default]
    Acrylic,
    MicaAlt,
    Mica,
    Solid,
}

impl BackdropMode {
    pub const ALL: [Self; 4] = [Self::Acrylic, Self::MicaAlt, Self::Mica, Self::Solid];

    pub fn label(self) -> &'static str {
        match self {
            Self::Acrylic => "Frosted glass",
            Self::MicaAlt => "Mica Alt",
            Self::Mica => "Mica",
            Self::Solid => "Solid",
        }
    }

    pub fn is_translucent(self) -> bool {
        !matches!(self, Self::Solid)
    }
}

/// Apply the window material, rounded corners and light/dark frame.
///
/// The backdrop is drawn by DWM behind our per-pixel-alpha OpenGL surface. We deliberately do
/// not extend the frame into the client area: that makes DWM paint its own minimize, maximize
/// and close buttons underneath ours.
pub fn apply_dwm_attributes(hwnd_isize: isize, is_dark: bool, backdrop_mode: BackdropMode) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
    };

    if hwnd_isize == 0 {
        return;
    }
    let hwnd = HWND(hwnd_isize as *mut core::ffi::c_void);

    unsafe fn set<T>(hwnd: HWND, attr: DWMWINDOWATTRIBUTE, value: T) -> bool {
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                attr,
                &value as *const T as *const core::ffi::c_void,
                std::mem::size_of::<T>() as u32,
            )
            .is_ok()
        }
    }

    set_menu_theme(is_dark);
    let backdrop = match backdrop_mode {
        BackdropMode::Acrylic => DWMSBT_TRANSIENTWINDOW,
        BackdropMode::MicaAlt => DWMSBT_TABBEDWINDOW,
        BackdropMode::Mica => DWMSBT_MAINWINDOW,
        BackdropMode::Solid => DWMSBT_NONE,
    };
    unsafe {
        set(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, is_dark as i32);
        set::<DWM_WINDOW_CORNER_PREFERENCE>(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        let applied = set(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, backdrop);
        // Windows 10 and the first Windows 11 release have no system backdrops.
        if !applied && backdrop_mode.is_translucent() {
            legacy::enable_acrylic(hwnd, is_dark);
        }
    }
    crate::windows::window::set_keep_glass_active(backdrop_mode.is_translucent());
}

/// Make the menus that Windows draws itself dark or light, like in File Explorer.
///
/// There is no public function for this. These two have been in place since Windows 10 1903
/// (build 18362); older versions have a different function under the same number.
fn set_menu_theme(is_dark: bool) {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{PCSTR, w};

    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();

    if super::registry::windows_build() < 18362 {
        return;
    }
    unsafe {
        let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        let by_number = |number: usize| GetProcAddress(uxtheme, PCSTR(number as *const u8));
        if let (Some(set_mode), Some(flush)) = (by_number(135), by_number(136)) {
            let set_mode: SetPreferredAppMode = std::mem::transmute(set_mode);
            let flush: FlushMenuThemes = std::mem::transmute(flush);
            set_mode(if is_dark { FORCE_DARK } else { FORCE_LIGHT });
            flush();
        }
    }
}

mod legacy {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::{s, w};

    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        gradient_color: u32, // 0xAABBGGRR
        animation_id: u32,
    }

    #[repr(C)]
    struct CompositionAttributeData {
        attribute: u32,
        data: *mut AccentPolicy,
        size: usize,
    }

    type SetWindowCompositionAttribute =
        unsafe extern "system" fn(HWND, *mut CompositionAttributeData) -> i32;

    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    pub unsafe fn enable_acrylic(hwnd: HWND, is_dark: bool) {
        unsafe {
            let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
                return;
            };
            let Some(address) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
                return;
            };
            let set_attribute: SetWindowCompositionAttribute = std::mem::transmute(address);
            let mut policy = AccentPolicy {
                state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
                flags: 2,
                gradient_color: if is_dark { 0x9920_2020 } else { 0x99F3_F3F3 },
                animation_id: 0,
            };
            let mut data = CompositionAttributeData {
                attribute: WCA_ACCENT_POLICY,
                data: &mut policy,
                size: std::mem::size_of::<AccentPolicy>(),
            };
            set_attribute(hwnd, &mut data);
        }
    }
}
