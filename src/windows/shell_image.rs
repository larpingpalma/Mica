//! Icons and thumbnails straight from the Windows shell, at the exact pixel size we draw.

use super::com::{shell_item, wide};
use egui::ColorImage;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHDefExtractIconW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES, SHGSI_ICONLOCATION, SHGetFileInfoW,
    SHGetStockIconInfo, SHSTOCKICONID, SHSTOCKICONINFO, SIID_FOLDER, SIID_LINK, SIID_RECYCLER,
    SIID_RECYCLERFULL, SIIGBF, SIIGBF_ICONONLY, SIIGBF_INCACHEONLY, SIIGBF_RESIZETOFIT,
    SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{Interface, PCWSTR};

/// What an image shows. Used as (part of) a cache key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageSource {
    /// A plain folder without a custom icon.
    Folder,
    /// Every file with this extension looks the same.
    Extension(Box<str>),
    /// This one item, and the time it was last changed.
    Item(PathBuf, u64),
    /// A shell location such as This PC, by parsing name.
    Shell(Cow<'static, str>),
    /// The Recycle Bin, and whether something is in it.
    RecycleBin(bool),
    /// The little arrow on shortcuts.
    LinkOverlay,
    /// An icon inside a program file.
    Program(Arc<str>, i32),
}

pub const THIS_PC: ImageSource =
    ImageSource::Shell(Cow::Borrowed("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
pub const HOME: ImageSource =
    ImageSource::Shell(Cow::Borrowed("::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"));
pub const NETWORK: ImageSource =
    ImageSource::Shell(Cow::Borrowed("::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"));

/// Load an image. `sample` is a real item to ask for shared icons (folder and extension).
pub fn load(source: &ImageSource, sample: &Path, px: u32, thumbnail: bool) -> Option<ColorImage> {
    match source {
        // In menus there is no real file to ask.
        ImageSource::Extension(extension) if sample.as_os_str().is_empty() => {
            type_icon(format!("x.{extension}").as_ref(), px)
        }
        ImageSource::Folder if sample.as_os_str().is_empty() => stock_icon(SIID_FOLDER, px),
        ImageSource::Folder | ImageSource::Extension(_) => {
            item_image(sample.as_os_str(), px, false)
        }
        ImageSource::Item(path, _) => {
            item_image(path.as_os_str(), px, thumbnail).or_else(|| type_icon(path, px))
        }
        ImageSource::Shell(name) => item_image((**name).as_ref(), px, false),
        ImageSource::RecycleBin(false) => stock_icon(SIID_RECYCLER, px),
        ImageSource::RecycleBin(true) => stock_icon(SIID_RECYCLERFULL, px),
        ImageSource::LinkOverlay => stock_icon(SIID_LINK, px),
        ImageSource::Program(file, index) => program_icon(file, *index, px),
    }
}

fn item_image(name: &std::ffi::OsStr, px: u32, thumbnail: bool) -> Option<ColorImage> {
    let flags = if thumbnail {
        SIIGBF_RESIZETOFIT
    } else {
        SIIGBF_ICONONLY
    };
    item_image_with(name, px, flags)
}

/// What a dragged file looks like. Never waits for a thumbnail that does not exist yet.
pub fn drag_picture(path: &Path, px: u32) -> Option<ColorImage> {
    item_image_with(
        path.as_os_str(),
        px,
        SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY,
    )
    .or_else(|| item_image(path.as_os_str(), px, false))
    .or_else(|| type_icon(path, px))
}

fn item_image_with(name: &std::ffi::OsStr, px: u32, flags: SIIGBF) -> Option<ColorImage> {
    let size = SIZE {
        cx: px as i32,
        cy: px as i32,
    };
    unsafe {
        let factory: IShellItemImageFactory = shell_item(name).ok()?.cast().ok()?;
        let bitmap = factory.GetImage(size, flags).ok()?;
        let image = bitmap_image(bitmap, false);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        image
    }
}

/// The icon of a file type, for files that are gone or cannot be reached.
fn type_icon(path: &Path, px: u32) -> Option<ColorImage> {
    let name = wide(path.file_name()?);
    let mut info = SHFILEINFOW::default();
    let size = if px <= 16 {
        SHGFI_SMALLICON
    } else {
        SHGFI_LARGEICON
    };
    unsafe {
        SHGetFileInfoW(
            PCWSTR(name.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_USEFILEATTRIBUTES | size,
        );
        icon_image(info.hIcon)
    }
}

fn stock_icon(id: SHSTOCKICONID, px: u32) -> Option<ColorImage> {
    let mut info = SHSTOCKICONINFO {
        cbSize: std::mem::size_of::<SHSTOCKICONINFO>() as u32,
        ..Default::default()
    };
    unsafe { SHGetStockIconInfo(id, SHGSI_ICONLOCATION, &mut info).ok()? };
    let path = { info.szPath };
    let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    program_icon(&String::from_utf16_lossy(&path[..len]), info.iIcon, px)
}

fn program_icon(file: &str, index: i32, px: u32) -> Option<ColorImage> {
    let file = wide(file);
    let mut icon = HICON::default();
    unsafe {
        SHDefExtractIconW(PCWSTR(file.as_ptr()), index, 0, Some(&mut icon), None, px)
            .ok()
            .ok()?;
        icon_image(icon)
    }
}

/// Takes ownership of the icon.
unsafe fn icon_image(icon: HICON) -> Option<ColorImage> {
    if icon.is_invalid() {
        return None;
    }
    unsafe {
        let mut info = ICONINFO::default();
        let image = GetIconInfo(icon, &mut info).ok().and_then(|()| {
            let image = bitmap_image(info.hbmColor, true);
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
            image
        });
        let _ = DestroyIcon(icon);
        image
    }
}

/// Whether the colours still have to be multiplied with the opacity. If they were already, none
/// could be brighter than it. Mixing this up gives icons hard, jagged edges.
pub fn is_straight(pixels: &[u8]) -> bool {
    let pixels = pixels.as_chunks::<4>().0;
    pixels.iter().any(|&[r, g, b, a]| r.max(g).max(b) > a)
}

/// Icons always have straight colours. The shell hands out both kinds without saying which.
unsafe fn bitmap_image(bitmap: HBITMAP, is_icon: bool) -> Option<ColorImage> {
    let mut info = BITMAP::default();
    unsafe {
        let read = GetObjectW(
            HGDIOBJ(bitmap.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&raw mut info).cast()),
        );
        if read == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 {
            return None;
        }
        let (w, h) = (info.bmWidth as usize, info.bmHeight as usize);
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: info.bmWidth,
                biHeight: -info.bmHeight, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; w * h * 4];
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines == 0 {
            return None;
        }

        let opaque = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2); // BGRA to RGBA
            if opaque {
                p[3] = 255;
            }
        }
        Some(if is_icon || is_straight(&pixels) {
            ColorImage::from_rgba_unmultiplied([w, h], &pixels)
        } else {
            ColorImage::from_rgba_premultiplied([w, h], &pixels)
        })
    }
}
