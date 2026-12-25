//! The picture that follows the pointer while files are dragged.

use super::shell_image;
use egui::{Color32, ColorImage};
use std::path::PathBuf;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_NOCLIP, DT_SINGLELINE, DT_VCENTER,
    DeleteDC, DeleteObject, DrawTextW, FW_SEMIBOLD, GdiFlush, HBITMAP, HGDIOBJ, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper2, SHDRAGIMAGE,
};
use windows::core::{Result, w};

const SIZE_PT: f32 = 96.0;
const BADGE_PT: f32 = 24.0;
const NO_COLOR_KEY: COLORREF = COLORREF(0xFFFF_FFFF);

/// Give the dragged files a picture: the first one, and how many there are.
///
/// Without this Windows shows an empty white card.
pub fn attach(hwnd: HWND, data: &IDataObject, paths: &[PathBuf]) -> Result<()> {
    let scale = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
    let Some(picture) = paths
        .first()
        .and_then(|path| shell_image::drag_picture(path, (SIZE_PT * scale) as u32))
    else {
        return Ok(());
    };
    unsafe {
        let helper: IDragSourceHelper2 =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32)?;
        let badge = (paths.len() > 1).then_some((paths.len(), (BADGE_PT * scale) as i32));
        let bitmap = draw(&picture, badge)?;
        let [w, h] = picture.resolution().map(|side| side as i32);
        let image = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: w, cy: h },
            // The pointer holds the picture near its lower edge, like in Explorer.
            ptOffset: POINT {
                x: w / 2,
                y: h - (8.0 * scale) as i32,
            },
            hbmpDragImage: bitmap,
            crColorKey: NO_COLOR_KEY,
        };
        // On success the bitmap belongs to the helper.
        helper.InitializeFromBitmap(&image, data).inspect_err(|_| {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        })
    }
}

/// `badge` is a number and the height of the box around it.
unsafe fn draw(picture: &ColorImage, badge: Option<(usize, i32)>) -> Result<HBITMAP> {
    let [w, h] = picture.resolution();
    let header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &header, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), w * h);
        for (pixel, color) in pixels.iter_mut().zip(picture.pixels()) {
            // egui's colours are premultiplied already.
            *pixel = [color.b(), color.g(), color.r(), color.a()];
        }
        if let Some((count, side)) = badge {
            draw_badge(bitmap, pixels, [w as i32, h as i32], count, side);
        }
        Ok(bitmap)
    }
}

unsafe fn draw_badge(
    bitmap: HBITMAP,
    pixels: &mut [[u8; 4]],
    [w, h]: [i32; 2],
    count: usize,
    side: i32,
) {
    let mut text: Vec<u16> = count.to_string().encode_utf16().collect();
    let width = side.max(side * (text.len() as i32 + 1) / 3).min(w);
    let side = side.min(h);
    let left = (w - width) / 2;
    let top = (h - side) / 2;
    let accent = super::registry::system_accent()
        .map_or(Color32::from_rgb(0, 95, 184), |(_, on_light)| on_light);
    let area = RECT {
        left,
        top,
        right: left + width,
        bottom: top + side,
    };
    let mut fill = |change: &dyn Fn(&mut [u8; 4])| {
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                change(&mut pixels[(y * w + x) as usize]);
            }
        }
    };
    fill(&|pixel| *pixel = [accent.b(), accent.g(), accent.r(), 255]);
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = CreateFontW(
            -(side * 14 / 24),
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            Default::default(),
            Default::default(),
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let old_bitmap = SelectObject(dc, HGDIOBJ(bitmap.0));
        let old_font = SelectObject(dc, HGDIOBJ(font.0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        DrawTextW(
            dc,
            &mut text,
            &mut area.clone(),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP,
        );
        let _ = GdiFlush();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let _ = DeleteDC(dc);
    }
    // GDI clears the alpha of every pixel it touches.
    fill(&|pixel| pixel[3] = 255);
}
