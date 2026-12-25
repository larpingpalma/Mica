//! Dragging files between Mica, File Explorer and other programs.
//!
//! Windows asks the drop target for its answer while the pointer moves, in between frames. The
//! UI therefore publishes where files can be dropped, and this module answers from that list.

use super::clipboard::hdrop_paths;
use super::com::{data_object, same_path, shell_item, wide};
use super::window;
use crate::filesystem::places;
use egui::Rect;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, POINTL, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM,
    STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_LBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CLSID_DragDropHelper, DROPDESCRIPTION, DROPIMAGE_COPY, DROPIMAGE_INVALID,
    DROPIMAGE_LINK, DROPIMAGE_MOVE, DROPIMAGE_NONE, HDROP, IDropTargetHelper, SHDoDragDrop,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONUP};
use windows::core::{Ref, Result, implement, w};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropKind {
    Copy,
    Move,
    Shortcut,
}

/// Files that were dropped onto a folder.
#[derive(Debug, Clone)]
pub struct DroppedFiles {
    pub paths: Vec<PathBuf>,
    pub dest_dir: PathBuf,
    pub kind: DropKind,
}

/// Where a drag is right now, in client pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct DragHover {
    pub x: i32,
    pub y: i32,
    pub target: Option<PathBuf>,
}

struct Zone {
    rect: [f32; 4],
    dir: PathBuf,
    name: String,
}

static ZONES: Mutex<Vec<Zone>> = Mutex::new(Vec::new());
static HOVER: Mutex<Option<DragHover>> = Mutex::new(None);
static DROPPED: Mutex<Vec<DroppedFiles>> = Mutex::new(Vec::new());
static SOURCE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Collects the places files can be dropped on during one frame. Later ones lie on top.
#[derive(Default)]
pub struct DropZones(Vec<(Rect, PathBuf, String)>);

impl DropZones {
    pub fn add(&mut self, rect: Rect, dir: &Path, name: &str) {
        if rect.is_positive() {
            self.0.push((rect, dir.to_path_buf(), name.to_owned()));
        }
    }

    pub fn publish(self, pixels_per_point: f32) {
        if let Ok(mut zones) = ZONES.lock() {
            *zones = self
                .0
                .into_iter()
                .map(|(r, dir, name)| Zone {
                    rect: [r.left(), r.top(), r.right(), r.bottom()].map(|v| v * pixels_per_point),
                    dir,
                    name,
                })
                .collect();
        }
    }
}

/// The current drag over the window, if any.
pub fn hover() -> Option<DragHover> {
    HOVER.lock().ok()?.clone()
}

pub fn take_dropped() -> Vec<DroppedFiles> {
    DROPPED
        .lock()
        .map(|mut d| std::mem::take(&mut *d))
        .unwrap_or_default()
}

fn set_hover(hover: Option<DragHover>) {
    if let Ok(mut current) = HOVER.lock()
        && *current != hover
    {
        *current = hover;
        window::request_repaint();
    }
}

/// Drag files out of the window. Returns once they were dropped.
///
/// Must run on the window's thread and outside of a frame, because Windows takes over the
/// message loop until the button is released.
pub fn drag_files(hwnd: isize, paths: Vec<PathBuf>) {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        // The button may already be up again by the time we get here.
        if GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON.0 as i32) < 0
            && let Ok(data) = data_object(&paths)
        {
            let _ = super::drag_image::attach(hwnd, &data, &paths);
            if let Ok(mut source) = SOURCE.lock() {
                *source = paths;
            }
            let effects = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
            let _ = SHDoDragDrop(Some(hwnd), &data, None, effects);
            if let Ok(mut source) = SOURCE.lock() {
                source.clear();
            }
        }
        // OLE swallowed the button release, so tell our own window about it.
        let _ = PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
    }
    set_hover(None);
}

/// The files Mica itself is dragging right now.
pub fn is_dragging_out() -> bool {
    SOURCE.lock().is_ok_and(|s| !s.is_empty())
}

/// What a drop would do: the modifier keys decide, otherwise move within a drive and copy
/// between drives.
pub fn choose_effect(
    paths: &[PathBuf],
    dest: &Path,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> Option<DropKind> {
    // Dropping on the Recycle Bin deletes, whatever keys are held down.
    if places::is_recycle_bin(dest) {
        return Some(DropKind::Move);
    }
    // A folder cannot go into itself.
    if paths.iter().any(|p| {
        same_path(p, dest)
            || dest
                .ancestors()
                .skip(1)
                .any(|ancestor| same_path(ancestor, p))
    }) {
        return None;
    }
    let kind = if alt || (ctrl && shift) {
        DropKind::Shortcut
    } else if ctrl {
        DropKind::Copy
    } else if shift {
        DropKind::Move
    } else {
        let root = |p: &Path| {
            p.components()
                .next()
                .map(|c| c.as_os_str().to_ascii_lowercase())
        };
        let same_drive = paths.iter().all(|p| root(p) == root(dest));
        if same_drive {
            DropKind::Move
        } else {
            DropKind::Copy
        }
    };
    let already_there = paths
        .iter()
        .all(|p| p.parent().is_some_and(|parent| same_path(parent, dest)));
    (kind != DropKind::Move || !already_there).then_some(kind)
}

fn format(cf: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn dragged_paths(data: &IDataObject) -> Vec<PathBuf> {
    unsafe {
        let Ok(mut medium) = data.GetData(&format(CF_HDROP.0)) else {
            return Vec::new();
        };
        let paths = hdrop_paths(HDROP(medium.u.hGlobal.0));
        ReleaseStgMedium(&mut medium);
        paths
    }
}

/// Pictures and attachments dragged from a browser or mail program are not files yet.
fn has_virtual_files(data: &IDataObject) -> bool {
    unsafe {
        let cf = RegisterClipboardFormatW(w!("FileGroupDescriptorW")) as u16;
        data.QueryGetData(&format(cf)).is_ok()
    }
}

/// The "Move to Documents" label next to the pointer.
fn set_description(data: &IDataObject, kind: Option<DropKind>, name: &str) {
    let fixed = |text: &str| {
        let mut out = [0u16; 260];
        for (slot, c) in out.iter_mut().zip(wide(text).into_iter().take(259)) {
            *slot = c;
        }
        out
    };
    let message = match kind {
        Some(DropKind::Copy) => "Copy to %1",
        Some(DropKind::Move) => "Move to %1",
        Some(DropKind::Shortcut) => "Create link in %1",
        None => "",
    };
    let description = DROPDESCRIPTION {
        r#type: match kind {
            Some(DropKind::Copy) => DROPIMAGE_COPY,
            Some(DropKind::Move) => DROPIMAGE_MOVE,
            Some(DropKind::Shortcut) => DROPIMAGE_LINK,
            None if name.is_empty() => DROPIMAGE_INVALID,
            None => DROPIMAGE_NONE,
        },
        szMessage: fixed(message),
        szInsert: fixed(name),
    };
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<DROPDESCRIPTION>()) else {
            return;
        };
        let ptr = GlobalLock(mem) as *mut DROPDESCRIPTION;
        if ptr.is_null() {
            return;
        }
        ptr.write_unaligned(description);
        let _ = GlobalUnlock(mem);
        let cf = RegisterClipboardFormatW(w!("DropDescription")) as u16;
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: mem },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        // On success the data object owns the memory.
        if data.SetData(&format(cf), &medium, true).is_err() {
            let mut medium = medium;
            ReleaseStgMedium(&mut medium);
        }
    }
}

#[derive(Default)]
struct Drag {
    data: Option<IDataObject>,
    paths: Vec<PathBuf>,
    has_virtual_files: bool,
    described: Option<(Option<DropKind>, String)>,
}

// Windows calls the drop target on the window's thread only, so its state lives there.
thread_local! {
    static DRAG: RefCell<Drag> = RefCell::default();
    /// Draws the picture of the dragged files next to the pointer.
    static HELPER: Option<IDropTargetHelper> =
        unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
}

#[implement(IDropTarget, Agile = false)]
struct Target {
    hwnd: isize,
}

impl Target {
    /// Work out what a drop at this point would do, and tell the UI where the pointer is.
    fn update(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL) -> Option<(PathBuf, DropKind)> {
        let mut point = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = ScreenToClient(HWND(self.hwnd as *mut _), &mut point);
        }
        let (x, y) = (point.x as f32, point.y as f32);
        let zone = ZONES.lock().ok().and_then(|zones| {
            zones
                .iter()
                .rev()
                .find(|z| x >= z.rect[0] && y >= z.rect[1] && x < z.rect[2] && y < z.rect[3])
                .map(|z| (z.dir.clone(), z.name.clone()))
        });

        let (paths, has_virtual_files) =
            DRAG.with_borrow(|drag| (drag.paths.clone(), drag.has_virtual_files));
        let mut name = String::new();
        let mut result = None;
        if let Some((dir, zone_name)) = zone {
            let kind = if !paths.is_empty() {
                let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
                choose_effect(
                    &paths,
                    &dir,
                    keys.0 & MK_CONTROL.0 != 0,
                    keys.0 & MK_SHIFT.0 != 0,
                    alt,
                )
            } else if has_virtual_files && !places::is_recycle_bin(&dir) {
                Some(DropKind::Copy)
            } else {
                None
            };
            name = zone_name;
            result = kind.map(|k| (dir, k));
        }

        let kind = result.as_ref().map(|(_, k)| *k);
        let description = (kind, name);
        let data = DRAG.with_borrow(|drag| {
            let is_new = drag.described.as_ref() != Some(&description);
            is_new.then(|| drag.data.clone()).flatten()
        });
        if let Some(data) = data {
            set_description(&data, description.0, &description.1);
            DRAG.with_borrow_mut(|drag| drag.described = Some(description));
        }
        set_hover(Some(DragHover {
            x: point.x,
            y: point.y,
            target: result.as_ref().map(|(dir, _)| dir.clone()),
        }));
        result
    }

    fn finish(&self) {
        DRAG.take();
        set_hover(None);
    }
}

fn effect_of(result: &Option<(PathBuf, DropKind)>, allowed: DROPEFFECT) -> DROPEFFECT {
    let wanted = match result {
        Some((_, DropKind::Copy)) => DROPEFFECT_COPY,
        Some((_, DropKind::Move)) => DROPEFFECT_MOVE,
        Some((_, DropKind::Shortcut)) => DROPEFFECT_LINK,
        None => return DROPEFFECT_NONE,
    };
    if allowed.0 & wanted.0 != 0 {
        wanted
    } else if allowed.0 & DROPEFFECT_COPY.0 != 0 {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

fn kind_of(effect: DROPEFFECT) -> Option<DropKind> {
    match effect {
        DROPEFFECT_COPY => Some(DropKind::Copy),
        DROPEFFECT_MOVE => Some(DropKind::Move),
        DROPEFFECT_LINK => Some(DropKind::Shortcut),
        _ => None,
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let data = data.ok()?;
        DRAG.set(Drag {
            paths: dragged_paths(data),
            has_virtual_files: has_virtual_files(data),
            data: Some(data.clone()),
            described: None,
        });
        let result = self.update(keys, pt);
        unsafe {
            *effect = effect_of(&result, *effect);
            if let Some(helper) = HELPER.with(Clone::clone) {
                let point = POINT { x: pt.x, y: pt.y };
                let _ = helper.DragEnter(HWND(self.hwnd as *mut _), data, &point, *effect);
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let result = self.update(keys, pt);
        unsafe {
            *effect = effect_of(&result, *effect);
            if let Some(helper) = HELPER.with(Clone::clone) {
                let _ = helper.DragOver(&POINT { x: pt.x, y: pt.y }, *effect);
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if let Some(helper) = HELPER.with(Clone::clone) {
            unsafe {
                let _ = helper.DragLeave();
            }
        }
        self.finish();
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let data = data.ok()?;
        let result = self.update(keys, pt);
        let allowed = unsafe { *effect };
        let chosen = effect_of(&result, allowed);
        unsafe {
            if let Some(helper) = HELPER.with(Clone::clone) {
                let _ = helper.Drop(data, &POINT { x: pt.x, y: pt.y }, chosen);
            }
            // We move files ourselves. Reporting "move" could make the source delete them too.
            *effect = if chosen == DROPEFFECT_MOVE {
                DROPEFFECT_NONE
            } else {
                chosen
            };
        }
        let paths = DRAG.with_borrow_mut(|drag| std::mem::take(&mut drag.paths));
        if let (Some((dest_dir, _)), Some(kind)) = (result, kind_of(chosen)) {
            if paths.is_empty() {
                drop_on_shell_folder(data, &dest_dir, pt);
            } else if let Ok(mut dropped) = DROPPED.lock() {
                dropped.push(DroppedFiles {
                    paths,
                    dest_dir,
                    kind,
                });
            }
        }
        self.finish();
        window::request_repaint();
        Ok(())
    }
}

/// Let the shell save files that only exist inside the dragging program.
fn drop_on_shell_folder(data: &IDataObject, dest_dir: &Path, pt: &POINTL) {
    unsafe {
        let Ok(folder) = shell_item(dest_dir) else {
            return;
        };
        let Ok(target) = folder.BindToHandler::<_, IDropTarget>(None, &BHID_SFUIObject) else {
            return;
        };
        let mut effect = DROPEFFECT_COPY;
        if target.DragEnter(data, MK_LBUTTON, *pt, &mut effect).is_ok() {
            effect = DROPEFFECT_COPY;
            let _ = target.Drop(data, MK_LBUTTON, *pt, &mut effect);
        }
    }
}

/// Accept files dragged onto the window. Call on the window's thread after OLE was set up.
pub fn register(hwnd: isize) {
    let target: IDropTarget = Target { hwnd }.into();
    unsafe {
        let window = HWND(hwnd as *mut _);
        let _ = RevokeDragDrop(window);
        let _ = RegisterDragDrop(window, &target);
    }
}
