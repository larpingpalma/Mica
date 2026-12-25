use egui::Color32;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE, RRF_RT_ANY, RegCloseKey,
    RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::core::{PCWSTR, PWSTR};

use super::com::wide;

/// Raw bytes of a registry value, or `None` if it does not exist.
pub fn read_value(root: HKEY, key: &str, value: &str) -> Option<Vec<u8>> {
    let key = wide(key);
    let value = wide(value);
    let mut size = 0u32;
    let mut kind = REG_VALUE_TYPE::default();
    unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_ANY,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let mut data = vec![0u8; size as usize];
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_ANY,
            Some(&mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
        data.truncate(size as usize);
        Some(data)
    }
}

pub fn read_u32(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let data = read_value(root, key, value)?;
    Some(u32::from_le_bytes(data.get(..4)?.try_into().ok()?))
}

/// All strings of a REG_SZ, REG_EXPAND_SZ or REG_MULTI_SZ value.
pub fn read_strings(root: HKEY, key: &str, value: &str) -> Vec<String> {
    let Some(data) = read_value(root, key, value) else {
        return Vec::new();
    };
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    units
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

pub fn read_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    read_strings(root, key, value).into_iter().next()
}

pub fn subkeys(root: HKEY, key: &str) -> Vec<String> {
    let key = wide(key);
    let mut out = Vec::new();
    unsafe {
        let mut handle = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(key.as_ptr()), None, KEY_READ, &mut handle).is_err() {
            return out;
        }
        for index in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let status = RegEnumKeyExW(
                handle,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            );
            if status.is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        let _ = RegCloseKey(handle);
    }
    out
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

pub fn system_uses_light_theme() -> bool {
    read_u32(HKEY_CURRENT_USER, PERSONALIZE, "AppsUseLightTheme").is_some_and(|v| v != 0)
}

/// The accent colours for controls on dark and on light backgrounds.
pub fn system_accent() -> Option<(Color32, Color32)> {
    // Eight RGBA colours: light 3, light 2, light 1, base, dark 1, dark 2, dark 3, complement.
    let palette = read_value(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
        "AccentPalette",
    )?;
    let colour = |i: usize| {
        let c = palette.get(i * 4..i * 4 + 3)?;
        Some(Color32::from_rgb(c[0], c[1], c[2]))
    };
    Some((colour(1)?, colour(4)?))
}

/// The build number of Windows, e.g. 22631. 0 if it cannot be read.
pub fn windows_build() -> u32 {
    read_string(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )
    .and_then(|number| number.parse().ok())
    .unwrap_or(0)
}
