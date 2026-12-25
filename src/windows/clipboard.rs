use super::com::wide;
use crate::error::{MicaError, MicaResult};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_MOVE};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::core::w;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropEffect {
    Copy,
    Move,
}

#[derive(Debug, Clone)]
pub struct ClipboardFiles {
    pub paths: Vec<PathBuf>,
    pub effect: DropEffect,
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> MicaResult<Self> {
        // Another program may be holding the clipboard for a moment.
        for attempt in 0..10 {
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Self);
            }
            if attempt < 9 {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        Err(MicaError::Clipboard(
            "another program is using the clipboard. Try again.".into(),
        ))
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Hand a block of memory to the clipboard, which owns it afterwards.
unsafe fn set_data(format: u32, bytes: &[u8]) -> MicaResult<()> {
    let fail = |what: &str| MicaError::Clipboard(format!("{what} failed"));
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len())
            .map_err(|_| fail("allocating memory"))?;
        let ptr = GlobalLock(mem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(mem));
            return Err(fail("locking memory"));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(mem);
        if SetClipboardData(format, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            return Err(fail("setting the data"));
        }
    }
    Ok(())
}

fn drop_effect_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
}

fn as_bytes(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

/// The CF_HDROP payload for a list of files.
fn hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut bytes = vec![0u8; std::mem::size_of::<DROPFILES>()];
    unsafe { std::ptr::write_unaligned(bytes.as_mut_ptr() as *mut DROPFILES, header) };
    for path in paths {
        bytes.extend(as_bytes(&wide(path)));
    }
    bytes.extend([0, 0]);
    bytes
}

pub fn set_clipboard_files(paths: &[PathBuf], effect: DropEffect) -> MicaResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let effect = match effect {
        DropEffect::Copy => DROPEFFECT_COPY.0,
        DropEffect::Move => DROPEFFECT_MOVE.0,
    };
    let _guard = ClipboardGuard::open()?;
    unsafe {
        EmptyClipboard().map_err(|e| MicaError::Clipboard(e.message()))?;
        set_data(CF_HDROP.0 as u32, &hdrop_bytes(paths))?;
        set_data(drop_effect_format(), &effect.to_le_bytes())
    }
}

/// Put text on the clipboard right away, instead of at the end of the frame.
pub fn set_clipboard_text(text: &str) -> MicaResult<()> {
    let _guard = ClipboardGuard::open()?;
    unsafe {
        EmptyClipboard().map_err(|e| MicaError::Clipboard(e.message()))?;
        set_data(CF_UNICODETEXT.0 as u32, &as_bytes(&wide(text)))
    }
}

pub fn get_clipboard_text() -> Option<String> {
    let _guard = ClipboardGuard::open().ok()?;
    unsafe {
        let mem = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
        let ptr = GlobalLock(mem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let text = windows::core::PCWSTR(ptr).to_string().ok();
        let _ = GlobalUnlock(mem);
        text
    }
}

/// File paths inside a drop handle, from the clipboard or a drag.
pub unsafe fn hdrop_paths(hdrop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(hdrop, u32::MAX, None);
        (0..count)
            .filter_map(|i| {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                let copied = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                (copied > 0).then(|| std::ffi::OsString::from_wide(&buf[..copied]).into())
            })
            .collect()
    }
}

pub fn get_clipboard_files() -> MicaResult<Option<ClipboardFiles>> {
    if !clipboard_has_files() {
        return Ok(None);
    }
    let _guard = ClipboardGuard::open()?;
    unsafe {
        let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) else {
            return Ok(None);
        };
        let paths = hdrop_paths(HDROP(handle.0));
        let mut effect = DropEffect::Copy;
        if let Ok(handle) = GetClipboardData(drop_effect_format()) {
            let mem = HGLOBAL(handle.0);
            let ptr = GlobalLock(mem) as *const u32;
            if !ptr.is_null() {
                let value = ptr.read_unaligned();
                if value & DROPEFFECT_MOVE.0 != 0 && value & DROPEFFECT_COPY.0 == 0 {
                    effect = DropEffect::Move;
                }
                let _ = GlobalUnlock(mem);
            }
        }
        Ok((!paths.is_empty()).then_some(ClipboardFiles { paths, effect }))
    }
}

pub fn clipboard_has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}

/// Changes whenever any program changes the clipboard.
pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Empty the clipboard, but only if nothing new was copied since `sequence`.
pub fn clear_clipboard_if_unchanged(sequence: u32) {
    if clipboard_sequence() == sequence
        && let Ok(_guard) = ClipboardGuard::open()
    {
        unsafe {
            let _ = EmptyClipboard();
        }
    }
}

/// "Copy as path" text: quoted, one per line, like Explorer.
pub fn paths_to_clipboard_text(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| format!("\"{}\"", p.display()))
        .collect::<Vec<_>>()
        .join("\r\n")
}
