//! Copy, move, rename and delete through IFileOperation: the same engine File Explorer uses,
//! with its progress window, conflict dialogs and administrator prompts.

use super::com::{Pidl, item_path, same_path, shell_item, wide};
use super::native_menu;
use super::recycle_bin;
use crate::error::{MicaError, MicaResult};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR,
    FOF_RENAMEONCOLLISION, FOF_WANTNUKEWARNING, FileOperation, IFileOperation,
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SHELLSTATEA,
    SHGetSetSettings, SSF_NOCONFIRMRECYCLE,
};
use windows::core::{HRESULT, PCWSTR, Ref, Result as WinResult, implement};

/// An item in the Recycle Bin and where it came from.
#[derive(Debug, Clone)]
pub struct RecycledItem {
    pub original: PathBuf,
    /// Where the Recycle Bin keeps it: `C:\$Recycle.Bin\...\$R123456.txt`.
    pub stored: PathBuf,
}

/// How to take back an operation. Reverting one yields the action that redoes it.
#[derive(Debug, Clone)]
pub enum UndoAction {
    /// Current path and the name it had before.
    Rename(Vec<(PathBuf, String)>),
    /// Original path and current path.
    Move(Vec<(PathBuf, PathBuf)>),
    /// Items that did not exist before.
    Created(Vec<PathBuf>),
    /// Items that went to the Recycle Bin.
    Recycled(Vec<RecycledItem>),
    /// Items that came back from the Recycle Bin, and what bringing them back is called.
    Restored(Vec<PathBuf>, &'static str),
}

impl UndoAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Rename(_) => "Rename",
            Self::Move(_) => "Move",
            Self::Created(_) => "New",
            Self::Recycled(_) => "Delete",
            Self::Restored(_, label) => label,
        }
    }
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub undo: Option<UndoAction>,
    /// Items to select in the folder afterwards.
    pub select: Vec<PathBuf>,
}

/// One finished item: its old path and its new path, which may be in the Recycle Bin.
struct Finished {
    source: Option<PathBuf>,
    target: Option<PathBuf>,
}

type Log = Arc<Mutex<Vec<Finished>>>;

#[implement(IFileOperationProgressSink)]
struct Sink(Log);

impl Sink {
    fn record(&self, source: Ref<IShellItem>, hr: HRESULT, new: Ref<IShellItem>) {
        // Skipped items report success without a new item.
        let Ok(new) = new.ok() else { return };
        if hr.is_err() {
            return;
        }
        let finished = Finished {
            source: source.ok().ok().and_then(item_path),
            target: item_path(new),
        };
        if let Ok(mut log) = self.0.lock() {
            log.push(finished);
        }
    }
}

impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> WinResult<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> WinResult<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        new: Ref<IShellItem>,
    ) -> WinResult<()> {
        self.record(item, hr, new);
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        new: Ref<IShellItem>,
    ) -> WinResult<()> {
        self.record(item, hr, new);
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        new: Ref<IShellItem>,
    ) -> WinResult<()> {
        self.record(item, hr, new);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        hr: HRESULT,
        new: Ref<IShellItem>,
    ) -> WinResult<()> {
        self.record(item, hr, new);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        folder: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        hr: HRESULT,
        new: Ref<IShellItem>,
    ) -> WinResult<()> {
        self.record(folder, hr, new);
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> WinResult<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> WinResult<()> {
        Ok(())
    }
}

fn failed(error: windows::core::Error) -> MicaError {
    const CANCELLED: u32 = 0x8007_04C7;
    const COPY_ENGINE_CANCELLED: u32 = 0x8027_0000;
    match error.code().0 as u32 {
        CANCELLED | COPY_ENGINE_CANCELLED => MicaError::Cancelled,
        _ => MicaError::FileOperation(error.message()),
    }
}

struct Operation {
    op: IFileOperation,
    log: Log,
}

impl Operation {
    fn new(flags: FILEOPERATION_FLAGS, owner: Option<isize>) -> MicaResult<Self> {
        let log = Log::default();
        let sink: IFileOperationProgressSink = Sink(log.clone()).into();
        unsafe {
            let op: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(failed)?;
            op.SetOperationFlags(flags).map_err(failed)?;
            op.Advise(&sink).map_err(failed)?;
            if let Some(owner) = owner {
                let _ = op.SetOwnerWindow(HWND(owner as *mut _));
            }
            Ok(Self { op, log })
        }
    }

    /// Run everything that was queued. Items that finished before a cancel still count.
    fn run(self) -> MicaResult<Vec<Finished>> {
        let result = unsafe { self.op.PerformOperations() }.map_err(failed);
        let log = std::mem::take(&mut *self.log.lock().map_err(|_| MicaError::Cancelled)?);
        match result {
            Err(e) if log.is_empty() => Err(e),
            Ok(())
                if log.is_empty()
                    && unsafe { self.op.GetAnyOperationsAborted() }
                        .is_ok_and(|aborted| aborted.as_bool()) =>
            {
                Err(MicaError::Cancelled)
            }
            _ => Ok(log),
        }
    }
}

fn item(path: &Path) -> MicaResult<IShellItem> {
    shell_item(path).map_err(|_| MicaError::NotFound(path.to_path_buf()))
}

/// Keep only the items that were asked for: folders also report everything inside them.
fn requested(log: Vec<Finished>, sources: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    log.into_iter()
        .filter_map(|f| {
            let source = f.source?;
            let original = sources.iter().find(|s| same_path(s, &source))?;
            Some((original.clone(), f.target.unwrap_or_default()))
        })
        .collect()
}

fn is_same_folder(source: &Path, dest_dir: &Path) -> bool {
    source.parent().is_some_and(|p| same_path(p, dest_dir))
}

/// Targets that already existed get replaced or merged, so undo must leave them alone.
fn existing_targets(sources: &[PathBuf], dest_dir: &Path) -> Vec<PathBuf> {
    sources
        .iter()
        .filter_map(|s| s.file_name().map(|n| dest_dir.join(n)))
        .filter(|p| p.symlink_metadata().is_ok())
        .collect()
}

pub fn copy_items(sources: &[PathBuf], dest_dir: &Path) -> MicaResult<Outcome> {
    let same_folder = sources.iter().all(|s| is_same_folder(s, dest_dir));
    let mut flags = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR;
    let mut existing = Vec::new();
    if same_folder {
        flags |= FOF_RENAMEONCOLLISION; // "file - Copy.txt"
    } else {
        existing = existing_targets(sources, dest_dir);
    }
    let op = Operation::new(flags, None)?;
    let dest = item(dest_dir)?;
    for source in sources {
        unsafe { op.op.CopyItem(&item(source)?, &dest, None, None) }.map_err(failed)?;
    }
    let done = requested(op.run()?, sources);
    let select: Vec<PathBuf> = done.into_iter().map(|(_, new)| new).collect();
    let created: Vec<PathBuf> = select
        .iter()
        .filter(|p| !existing.iter().any(|e| same_path(e, p)))
        .cloned()
        .collect();
    Ok(Outcome {
        undo: (!created.is_empty()).then_some(UndoAction::Created(created)),
        select,
    })
}

pub fn move_items(sources: &[PathBuf], dest_dir: &Path) -> MicaResult<Outcome> {
    let sources: Vec<PathBuf> = sources
        .iter()
        .filter(|s| !is_same_folder(s, dest_dir))
        .cloned()
        .collect();
    if sources.is_empty() {
        return Ok(Outcome::default());
    }
    let existing = existing_targets(&sources, dest_dir);
    let op = Operation::new(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR, None)?;
    let dest = item(dest_dir)?;
    for source in &sources {
        unsafe { op.op.MoveItem(&item(source)?, &dest, None, None) }.map_err(failed)?;
    }
    let done = requested(op.run()?, &sources);
    let select = done.iter().map(|(_, new)| new.clone()).collect();
    let moved: Vec<_> = done
        .into_iter()
        .filter(|(_, new)| !existing.iter().any(|e| same_path(e, new)))
        .collect();
    Ok(Outcome {
        undo: (!moved.is_empty()).then_some(UndoAction::Move(moved)),
        select,
    })
}

pub fn rename_items(items: &[(PathBuf, String)], owner: Option<isize>) -> MicaResult<Outcome> {
    let op = Operation::new(FOF_ALLOWUNDO, owner)?;
    for (path, name) in items {
        let name = wide(name);
        unsafe { op.op.RenameItem(&item(path)?, PCWSTR(name.as_ptr()), None) }.map_err(failed)?;
    }
    let sources: Vec<PathBuf> = items.iter().map(|(p, _)| p.clone()).collect();
    let done = requested(op.run()?, &sources);
    let select = done.iter().map(|(_, new)| new.clone()).collect();
    let undo: Vec<_> = done
        .into_iter()
        .filter_map(|(old, new)| Some((new, old.file_name()?.to_string_lossy().into_owned())))
        .collect();
    Ok(Outcome {
        undo: (!undo.is_empty()).then_some(UndoAction::Rename(undo)),
        select,
    })
}

fn asks_before_recycling() -> bool {
    let mut state = SHELLSTATEA::default();
    unsafe {
        SHGetSetSettings(Some(&mut state), SSF_NOCONFIRMRECYCLE, false);
        // fNoConfirmRecycle is the third bit of the flags.
        let flags = std::ptr::read_unaligned((&raw const state).cast::<u32>());
        flags & 0b100 == 0
    }
}

/// Windows asks before something is gone for good, but not for items that are already in the
/// Recycle Bin. The caller has to do that.
pub fn delete_items(
    paths: &[PathBuf],
    permanent: bool,
    confirm: bool,
    owner: Option<isize>,
) -> MicaResult<Outcome> {
    let is_recycled = paths.iter().any(|p| recycle_bin::is_stored(p));
    let flags = if permanent && confirm && !is_recycled {
        FILEOPERATION_FLAGS(0)
    } else if permanent {
        FOF_NOCONFIRMATION
    } else if confirm && asks_before_recycling() {
        FOF_ALLOWUNDO | FOF_WANTNUKEWARNING
    } else {
        // Still warns when something is too big for the Recycle Bin and would be gone for good.
        FOF_ALLOWUNDO | FOF_WANTNUKEWARNING | FOF_NOCONFIRMATION
    };
    let op = Operation::new(flags, owner)?;
    if is_recycled {
        // Deleted through the Recycle Bin, so that it also forgets about them.
        let found = recycle_bin::find(paths);
        if let (true, Some(gone)) = (found.is_empty(), paths.first()) {
            return Err(MicaError::NotFound(gone.clone()));
        }
        for (_, item) in &found {
            unsafe { op.op.DeleteItem(item, None) }.map_err(failed)?;
        }
    } else {
        for path in paths {
            unsafe { op.op.DeleteItem(&item(path)?, None) }.map_err(failed)?;
        }
    }
    let log = op.run()?;
    recycle_bin::forget(paths);
    let recycled: Vec<_> = requested(log, paths)
        .into_iter()
        .filter(|(_, stored)| !stored.as_os_str().is_empty())
        .map(|(original, stored)| RecycledItem { original, stored })
        .collect();
    Ok(Outcome {
        undo: (!recycled.is_empty()).then_some(UndoAction::Recycled(recycled)),
        select: Vec::new(),
    })
}

/// Put items from the Recycle Bin back where they came from. `label` names this in the redo or
/// undo menu.
pub fn restore(
    items: &[RecycledItem],
    label: &'static str,
    owner: Option<isize>,
) -> MicaResult<Outcome> {
    let stored: Vec<PathBuf> = items.iter().map(|i| i.stored.clone()).collect();
    let mut restored = Vec::new();
    let mut error = None;
    for (path, item) in recycle_bin::find(&stored) {
        let Some(recycled) = items.iter().find(|i| same_path(&i.stored, &path)) else {
            continue;
        };
        let result = unsafe { item.BindToHandler(None, &BHID_SFUIObject) }
            .and_then(|menu| native_menu::invoke_verb(&menu, owner.unwrap_or(0), "undelete"));
        if let Err(e) = result {
            error = Some(failed(e));
            break;
        }
        // It stays if someone decided against replacing a newer file.
        if path.symlink_metadata().is_err() {
            restored.push(recycled.original.clone());
        }
    }
    recycle_bin::forget(&stored);
    if restored.is_empty() {
        return match (error, items.first()) {
            (Some(error), _) => Err(error),
            (None, Some(item)) if item.stored.symlink_metadata().is_err() => {
                Err(MicaError::NotFound(item.original.clone()))
            }
            _ => Err(MicaError::Cancelled),
        };
    }
    Ok(Outcome {
        select: restored.clone(),
        undo: Some(UndoAction::Restored(restored, label)),
    })
}

/// Undo or redo an operation.
pub fn revert(action: UndoAction, owner: Option<isize>) -> MicaResult<Outcome> {
    match action {
        UndoAction::Rename(items) => rename_items(&items, owner),
        UndoAction::Created(paths) | UndoAction::Restored(paths, _) => {
            delete_items(&paths, false, false, owner)
        }
        UndoAction::Recycled(items) => restore(&items, "Delete", owner),
        UndoAction::Move(items) => {
            let op = Operation::new(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR, None)?;
            for (original, current) in &items {
                let (Some(parent), Some(name)) = (original.parent(), original.file_name()) else {
                    continue;
                };
                let name = wide(name);
                unsafe {
                    op.op
                        .MoveItem(&item(current)?, &item(parent)?, PCWSTR(name.as_ptr()), None)
                }
                .map_err(failed)?;
            }
            let sources: Vec<PathBuf> = items.into_iter().map(|(_, current)| current).collect();
            let done = requested(op.run()?, &sources);
            Ok(Outcome {
                select: done.iter().map(|(_, new)| new.clone()).collect(),
                undo: Some(UndoAction::Move(done)),
            })
        }
    }
}

/// "name", "name (2)", "name (3)", ...
pub fn unique_path(dir: &Path, base: &str, ext: Option<&str>) -> PathBuf {
    let suffix = ext.map(|e| format!(".{e}")).unwrap_or_default();
    std::iter::once(format!("{base}{suffix}"))
        .chain((2..).map(|i| format!("{base} ({i}){suffix}")))
        .map(|name| dir.join(name))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| dir.join(base))
}

/// Create an item with the shell, which can ask for administrator rights.
fn create_with_shell(target: &Path, is_dir: bool, owner: Option<isize>) -> MicaResult<()> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(MicaError::NotFound(target.to_path_buf()));
    };
    let op = Operation::new(FOF_ALLOWUNDO, owner)?;
    let name = wide(name);
    let attributes = if is_dir {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    unsafe {
        op.op
            .NewItem(&item(dir)?, attributes.0, PCWSTR(name.as_ptr()), None, None)
    }
    .map_err(failed)?;
    op.run().map(|_| ())
}

pub fn create_folder(dir: &Path, owner: Option<isize>) -> MicaResult<PathBuf> {
    let target = unique_path(dir, "New folder", None);
    match std::fs::create_dir(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            create_with_shell(&target, true, owner)?;
        }
        result => result.map_err(|e| MicaError::from_io(&target, e))?,
    }
    Ok(target)
}

pub fn create_file(
    dir: &Path,
    type_name: &str,
    extension: &str,
    contents: &[u8],
    owner: Option<isize>,
) -> MicaResult<PathBuf> {
    let target = unique_path(dir, &format!("New {type_name}"), Some(extension));
    match std::fs::write(&target, contents) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            create_with_shell(&target, false, owner)?;
        }
        result => result.map_err(|e| MicaError::from_io(&target, e))?,
    }
    Ok(target)
}

/// Create shortcuts, for dragging with Alt held down or "Paste shortcut".
pub fn create_shortcuts(sources: &[PathBuf], dest_dir: &Path) -> MicaResult<Outcome> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface;

    let mut created = Vec::new();
    for source in sources {
        let name = source.file_name().unwrap_or(source.as_os_str());
        let base = format!("{} - Shortcut", name.to_string_lossy());
        let target = unique_path(dest_dir, &base, Some("lnk"));
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(failed)?;
            let pidl = Pidl::parse(source).map_err(failed)?;
            link.SetIDList(pidl.as_ptr()).map_err(failed)?;
            if let Some(parent) = source.parent() {
                let parent = wide(parent);
                let _ = link.SetWorkingDirectory(PCWSTR(parent.as_ptr()));
            }
            let file: IPersistFile = link.cast().map_err(failed)?;
            let wide_target = wide(&target);
            file.Save(PCWSTR(wide_target.as_ptr()), true)
                .map_err(failed)?;
        }
        created.push(target);
    }
    Ok(Outcome {
        undo: Some(UndoAction::Created(created.clone())),
        select: created,
    })
}
