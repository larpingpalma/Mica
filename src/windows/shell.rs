//! Opening things and other everyday shell actions.

use super::com::{ComApartment, data_object, shell_item, spawn_sta, take_pwstr, wide};
use super::file_operations::unique_path;
use super::format;
use super::native_menu;
use super::registry;
use crate::error::{MicaError, MicaResult};
use std::ffi::OsStr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
use windows::Win32::UI::Shell::{
    ASSOC_FILTER_RECOMMENDED, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads,
    FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Templates, FOLDERID_Videos, IAssocHandler,
    IShellItem2, KF_FLAG_DEFAULT, KF_FLAG_DONT_VERIFY, KNOWN_FOLDER_FLAG, OAIF_ALLOW_REGISTRATION,
    OAIF_EXEC, OPENASINFO, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHAssocEnumHandlers,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, SHOpenWithDialog, SIGDN_NORMALDISPLAY,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, Interface, PCWSTR};

#[derive(Debug, Clone, PartialEq)]
pub struct KnownFolder {
    pub name: String,
    pub path: PathBuf,
}

fn known_folder(id: &GUID, flags: KNOWN_FOLDER_FLAG) -> Option<PathBuf> {
    let path = unsafe { SHGetKnownFolderPath(id, flags, None).ok()? };
    Some(PathBuf::from(take_pwstr(path)))
}

/// Where Downloads is, without checking the disk, which could be slow or asleep.
pub fn downloads() -> Option<PathBuf> {
    known_folder(&FOLDERID_Downloads, KF_FLAG_DONT_VERIFY)
}

/// Desktop, Downloads and the libraries, with the names the user sees in their language.
pub fn get_known_folders() -> Vec<KnownFolder> {
    [
        &FOLDERID_Desktop,
        &FOLDERID_Downloads,
        &FOLDERID_Documents,
        &FOLDERID_Pictures,
        &FOLDERID_Music,
        &FOLDERID_Videos,
    ]
    .into_iter()
    .filter_map(|id| {
        let path = known_folder(id, KF_FLAG_DEFAULT)?;
        let name = shell_item(&path)
            .ok()
            .and_then(|item| super::com::item_name(&item, SIGDN_NORMALDISPLAY))
            .or_else(|| path.file_name().map(OsStr::to_os_string))?;
        Some(KnownFolder {
            name: name.to_string_lossy().into_owned(),
            path,
        })
    })
    .collect()
}

pub fn user_profile() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// "%APPDATA%\Mica" with the variables filled in.
pub fn expand_environment(text: &str) -> String {
    let source = wide(text);
    let mut buf = vec![0u16; 4096];
    let len =
        unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buf)) } as usize;
    if len == 0 || len > buf.len() {
        return text.to_owned();
    }
    String::from_utf16_lossy(&buf[..len - 1])
}

fn execute(
    file: &OsStr,
    parameters: &str,
    directory: Option<&Path>,
    owner: isize,
    quiet: bool,
) -> windows::core::Result<()> {
    let file = wide(file);
    let parameters = wide(parameters);
    let directory = directory.map(wide);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: HWND(owner as *mut _),
        // No verb means "whatever a double-click does", which is not always "open".
        lpVerb: PCWSTR::null(),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: directory
            .as_ref()
            .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if quiet {
        info.fMask |= SEE_MASK_FLAG_NO_UI;
    }
    unsafe { ShellExecuteExW(&mut info) }
}

/// Open a file like a double-click does. Windows reports problems itself.
pub fn open_file(path: PathBuf, owner: isize) {
    spawn_sta("open", move || {
        let _ = execute(path.as_os_str(), "", path.parent(), owner, false);
    });
}

/// The folder a shortcut leads to, if it leads to one.
pub fn shortcut_folder(path: &Path) -> Option<PathBuf> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
    let item: IShellItem2 = shell_item(path).ok()?.cast().ok()?;
    let target = unsafe { item.GetString(&PKEY_Link_TargetParsingPath).ok()? };
    let target = PathBuf::from(take_pwstr(target));
    target.is_dir().then_some(target)
}

/// Run what was typed into the address bar, e.g. "cmd" or "notepad file.txt".
pub fn run_command(line: &str, directory: &Path) -> MicaResult<()> {
    let line = line.trim();
    let whole = execute(line.as_ref(), "", Some(directory), 0, true);
    if whole.is_ok() {
        return Ok(());
    }
    if let Some((program, parameters)) = line.split_once(' ')
        && execute(program.as_ref(), parameters, Some(directory), 0, true).is_ok()
    {
        return Ok(());
    }
    Err(MicaError::NotFound(PathBuf::from(line)))
}

pub fn show_properties(paths: Vec<PathBuf>, owner: isize) -> MicaResult<()> {
    native_menu::invoke_on(&paths, owner, "properties")
        .map_err(|e| MicaError::Win32(format!("Properties are not available: {}", e.message())))
}

/// Open the Windows share window. Only files can be shared.
pub fn share(paths: &[PathBuf], owner: isize) -> MicaResult<()> {
    native_menu::invoke_on(paths, owner, "Windows.ModernShare")
        .map_err(|e| MicaError::Win32(format!("Sharing is not available: {}", e.message())))
}

pub fn open_in_terminal(dir: &Path) -> MicaResult<()> {
    if std::process::Command::new("wt.exe")
        .arg("-d")
        .arg(dir)
        .spawn()
        .is_ok()
    {
        return Ok(());
    }
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    std::process::Command::new("powershell.exe")
        .current_dir(dir)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(|e| MicaError::Win32(format!("Windows Terminal could not be started: {e}")))
}

/// Start the "Create Shortcut" wizard, which fills in a new, empty shortcut.
pub fn new_shortcut(dir: &Path) -> MicaResult<()> {
    let link = unique_path(dir, "New shortcut", Some("lnk"));
    std::fs::write(&link, []).map_err(|e| MicaError::from_io(&link, e))?;
    std::process::Command::new("rundll32.exe")
        .raw_arg(format!("appwiz.cpl,NewLinkHere {}", link.display()))
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            let _ = std::fs::remove_file(&link);
            MicaError::Win32(format!("The shortcut wizard could not be started: {e}"))
        })
}

pub fn open_in_explorer(path: &Path) -> MicaResult<()> {
    let argument = if path.is_dir() {
        format!("\"{}\"", path.display())
    } else {
        format!("/select,\"{}\"", path.display())
    };
    std::process::Command::new("explorer.exe")
        .raw_arg(argument)
        .spawn()
        .map(|_| ())
        .map_err(|e| MicaError::Win32(format!("File Explorer could not be started: {e}")))
}

/// Open another Mica window at `path`.
pub fn open_new_window(path: &Path) -> MicaResult<()> {
    let program = std::env::current_exe()?;
    std::process::Command::new(program).arg(path).spawn()?;
    Ok(())
}

/// A program from the "Open with" menu.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenWithApp {
    pub name: String,
    /// Identifies the program when it is chosen.
    pub id: String,
    pub icon: Option<(Arc<str>, i32)>,
}

fn handlers(extension: &str) -> Vec<IAssocHandler> {
    let extension = wide(format!(".{extension}"));
    let mut out = Vec::new();
    unsafe {
        let Ok(list) = SHAssocEnumHandlers(PCWSTR(extension.as_ptr()), ASSOC_FILTER_RECOMMENDED)
        else {
            return out;
        };
        loop {
            let mut next = [None];
            if list.Next(&mut next, None).is_err() {
                break;
            }
            match next[0].take() {
                Some(handler) => out.push(handler),
                None => break,
            }
        }
    }
    out
}

fn handler_id(handler: &IAssocHandler) -> String {
    unsafe { handler.GetName() }
        .map(|n| take_pwstr(n).to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn open_with_apps(extension: &str) -> Vec<OpenWithApp> {
    let mut apps: Vec<OpenWithApp> = Vec::new();
    for handler in handlers(extension) {
        let Ok(name) = (unsafe { handler.GetUIName() }) else {
            continue;
        };
        let name = take_pwstr(name).to_string_lossy().into_owned();
        if apps.iter().any(|a| a.name == name) {
            continue;
        }
        let mut path = windows::core::PWSTR::null();
        let mut index = 0;
        let icon = unsafe { handler.GetIconLocation(&mut path, &mut index) }
            .ok()
            .map(|()| take_pwstr(path).to_string_lossy().into_owned())
            // Store apps use resource names here instead of files.
            .filter(|p| !p.starts_with('@') && !p.is_empty())
            .map(|p| (Arc::from(p), index));
        apps.push(OpenWithApp {
            id: handler_id(&handler),
            name,
            icon,
        });
    }
    apps
}

pub fn open_with(path: PathBuf, app_id: String) {
    spawn_sta("open-with", move || {
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        let handler = handlers(&extension)
            .into_iter()
            .find(|h| handler_id(h) == app_id);
        if let (Some(handler), Ok(data)) = (handler, data_object(std::slice::from_ref(&path))) {
            unsafe {
                let _ = handler.Invoke(&data);
            }
        }
    });
}

/// "How do you want to open this file?"
pub fn choose_app(path: PathBuf, owner: isize) {
    spawn_sta("choose-app", move || {
        let file = wide(&path);
        let info = OPENASINFO {
            pcszFile: PCWSTR(file.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
        };
        unsafe {
            let _ = SHOpenWithDialog(Some(HWND(owner as *mut _)), &info);
        }
    });
}

/// An entry of the "New" menu.
#[derive(Debug, Clone, PartialEq)]
pub struct NewItemType {
    pub extension: String,
    pub name: String,
    contents: NewContents,
}

#[derive(Debug, Clone, PartialEq)]
enum NewContents {
    Bytes(Vec<u8>),
    Template(PathBuf),
}

impl NewItemType {
    pub fn text_document() -> Self {
        Self {
            extension: "txt".into(),
            name: format::type_name("txt", false).to_string(),
            contents: NewContents::Bytes(Vec::new()),
        }
    }

    pub fn contents(&self) -> std::io::Result<Vec<u8>> {
        match &self.contents {
            NewContents::Bytes(bytes) => Ok(bytes.clone()),
            NewContents::Template(path) => std::fs::read(path),
        }
    }
}

/// The document types Explorer offers in its "New" menu on this computer.
pub fn new_item_types() -> Vec<NewItemType> {
    let classes = registry::read_strings(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Discardable\PostSetup\ShellNew",
        "Classes",
    );
    let mut types: Vec<NewItemType> = classes
        .iter()
        .filter_map(|class| new_item_type(class.strip_prefix('.')?))
        // Shortcuts have their own entry, and libraries only work in the Libraries folder.
        .filter(|t| !matches!(t.extension.as_str(), "lnk" | "library-ms"))
        .collect();
    if !types.iter().any(|t| t.extension == "txt") {
        types.push(NewItemType::text_document());
    }
    types.sort_by_key(|t| t.name.to_lowercase());
    types
}

fn new_item_type(extension: &str) -> Option<NewItemType> {
    let class = format!(".{extension}");
    let program = registry::read_string(HKEY_CLASSES_ROOT, &class, "").unwrap_or_default();
    let contents = [
        format!(r"{class}\ShellNew"),
        format!(r"{class}\{program}\ShellNew"),
    ]
    .iter()
    .find_map(|key| {
        if let Some(name) = registry::read_string(HKEY_CLASSES_ROOT, key, "FileName") {
            let name = expand_environment(&name);
            let candidates = [
                Some(PathBuf::from(&name)),
                known_folder(&FOLDERID_Templates, KF_FLAG_DEFAULT).map(|d| d.join(&name)),
                std::env::var_os("WINDIR").map(|d| Path::new(&d).join("ShellNew").join(&name)),
            ];
            return candidates
                .into_iter()
                .flatten()
                .find(|p| p.is_absolute() && p.is_file())
                .map(NewContents::Template);
        }
        if let Some(data) = registry::read_value(HKEY_CLASSES_ROOT, key, "Data") {
            return Some(NewContents::Bytes(data));
        }
        registry::read_value(HKEY_CLASSES_ROOT, key, "NullFile")
            .map(|_| NewContents::Bytes(Vec::new()))
    })?;
    Some(NewItemType {
        extension: extension.to_owned(),
        name: format::type_name(extension, false).to_string(),
        contents,
    })
}

/// COM for the window's own thread. Drag and drop needs OLE rather than plain COM.
pub fn initialize_ole() {
    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
    }
}

#[allow(dead_code)]
pub fn com_for_test() -> ComApartment {
    ComApartment::new()
}
