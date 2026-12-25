use crate::background::messages::{AddressTarget, BgEvent, FileOpRequest, History, Places, TabId};
use crate::error::{MicaError, MicaResult};
use crate::filesystem::directory::{sort_entries, visit_directory};
use crate::filesystem::metadata::SortConfig;
use crate::filesystem::search::{matches_query, search_directories};
use crate::filesystem::{drives, navigation, places};
use crate::windows::clipboard::clear_clipboard_if_unchanged;
use crate::windows::com::spawn_sta;
use crate::windows::file_operations::{self as ops, Outcome, UndoAction};
use crate::windows::{quick_access, recycle_bin, shell};
use crossbeam_channel::{Receiver, Sender, unbounded};
use egui::Context;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Show the first items of a slow folder after this long.
const FIRST_RESULTS: Duration = Duration::from_millis(250);

/// Sends results to the UI and wakes it up.
#[derive(Clone)]
pub struct Events {
    tx: Sender<BgEvent>,
    ctx: Context,
}

impl Events {
    pub fn send(&self, event: BgEvent) {
        let _ = self.tx.send(event);
        self.ctx.request_repaint();
    }
}

/// Runs everything that touches a disk away from the UI thread.
///
/// Each job gets its own thread. A disconnected network drive can block one for a minute, and
/// must not hold up anything else.
pub struct BackgroundWorkers {
    events: Events,
    rx: Receiver<BgEvent>,
    active_ops: Arc<AtomicUsize>,
    loading_places: Arc<AtomicBool>,
}

impl BackgroundWorkers {
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = unbounded();
        Self {
            events: Events { tx, ctx },
            rx,
            active_ops: Arc::default(),
            loading_places: Arc::default(),
        }
    }

    pub fn events(&self) -> Events {
        self.events.clone()
    }

    pub fn try_recv(&self) -> Option<BgEvent> {
        self.rx.try_recv().ok()
    }

    pub fn list_directory(
        &self,
        tab_id: TabId,
        generation: u64,
        path: PathBuf,
        show_hidden: bool,
        sort: SortConfig,
        cancel: Arc<AtomicBool>,
    ) {
        let events = self.events();
        spawn_sta("list", move || {
            let mut batch = Vec::new();
            let mut last_sent = Instant::now();
            let result = visit_directory(&path, show_hidden, |entry| {
                batch.push(entry);
                if last_sent.elapsed() > FIRST_RESULTS {
                    last_sent = Instant::now();
                    events.send(BgEvent::Entries {
                        tab_id,
                        generation,
                        entries: std::mem::take(&mut batch),
                    });
                }
                !cancel.load(Ordering::Relaxed)
            });
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            match result {
                Ok(()) => {
                    sort_entries(&mut batch, sort);
                    events.send(BgEvent::Entries {
                        tab_id,
                        generation,
                        entries: batch,
                    });
                    events.send(BgEvent::Completed { tab_id, generation });
                }
                Err(error) => events.send(BgEvent::Failed {
                    tab_id,
                    generation,
                    error,
                }),
            }
        });
    }

    pub fn search(
        &self,
        tab_id: TabId,
        generation: u64,
        location: PathBuf,
        query: String,
        show_hidden: bool,
        cancel: Arc<AtomicBool>,
    ) {
        let events = self.events();
        spawn_sta("search", move || {
            if places::is_recycle_bin(&location) {
                let mut entries = Vec::new();
                let _ = visit_directory(&location, show_hidden, |entry| {
                    if matches_query(&entry.name, &query) {
                        entries.push(entry);
                    }
                    !cancel.load(Ordering::Relaxed)
                });
                events.send(BgEvent::Entries {
                    tab_id,
                    generation,
                    entries,
                });
                events.send(BgEvent::Completed { tab_id, generation });
                return;
            }
            let roots = if places::is_home(&location) {
                shell::user_profile().into_iter().collect()
            } else if places::is_this_pc(&location) {
                drives::list_drives().into_iter().map(|d| d.path).collect()
            } else {
                vec![location]
            };
            search_directories(&roots, &query, show_hidden, &cancel, |entries| {
                events.send(BgEvent::Entries {
                    tab_id,
                    generation,
                    entries,
                });
            });
            events.send(BgEvent::Completed { tab_id, generation });
        });
    }

    /// Reload drives, Quick access and cloud folders. The result only arrives once, even if
    /// this is called again in the meantime.
    pub fn refresh_places(&self) {
        if !self.loading_places.swap(true, Ordering::Relaxed) {
            let events = self.events();
            let loading = self.loading_places.clone();
            spawn_sta("places", move || {
                let places = load_places();
                loading.store(false, Ordering::Relaxed);
                events.send(BgEvent::Places(places));
            });
        }
    }

    pub fn change_quick_access(&self, path: PathBuf, pin: bool) {
        let events = self.events();
        spawn_sta("quick-access", move || {
            let result = if pin {
                quick_access::pin(&path)
            } else {
                quick_access::remove(&path)
            };
            if let Err(e) = result {
                events.send(BgEvent::ShellFailed {
                    error: MicaError::Win32(format!(
                        "Quick access could not be changed: {}",
                        e.message()
                    )),
                });
            }
            // The shell updates its list a moment later.
            std::thread::sleep(Duration::from_millis(300));
            events.send(BgEvent::Places(load_places()));
        });
    }

    /// Find out what the text in the address bar means.
    pub fn resolve_address(&self, tab_id: TabId, text: String, current: PathBuf) {
        let events = self.events();
        spawn_sta("address", move || {
            let result = resolve_address(&text, &current);
            events.send(BgEvent::AddressResolved { tab_id, result });
        });
    }

    pub fn suggest(&self, input: String) {
        let events = self.events();
        spawn_sta("suggest", move || {
            let folders = navigation::autocomplete_path(&input);
            events.send(BgEvent::Suggestions { input, folders });
        });
    }

    pub fn list_subfolders(&self, parent: PathBuf, show_hidden: bool) {
        let events = self.events();
        spawn_sta("subfolders", move || {
            let folders = navigation::list_subdirectories(&parent, show_hidden);
            events.send(BgEvent::Subfolders { parent, folders });
        });
    }

    pub fn find_open_with_apps(&self, extension: String) {
        let events = self.events();
        spawn_sta("open-with-list", move || {
            let apps = shell::open_with_apps(&extension);
            events.send(BgEvent::OpenWithApps { extension, apps });
        });
    }

    pub fn load_text_preview(&self, path: PathBuf) {
        let events = self.events();
        spawn_sta("text-preview", move || {
            let text = read_text(&path);
            events.send(BgEvent::TextPreview { path, text });
        });
    }

    /// Run a shell action that may fail, and report the failure.
    pub fn shell_action(&self, action: impl FnOnce() -> MicaResult<()> + Send + 'static) {
        let events = self.events();
        spawn_sta("shell-action", move || {
            if let Err(error) = action() {
                events.send(BgEvent::ShellFailed { error });
            }
        });
    }

    pub fn file_op(&self, tab_id: TabId, owner: Option<isize>, request: FileOpRequest) {
        let events = self.events();
        let active = self.active_ops.clone();
        active.fetch_add(1, Ordering::SeqCst);
        spawn_sta("file-op", move || {
            let history = match &request {
                FileOpRequest::Undo(_) => History::Undone,
                FileOpRequest::Redo(_) => History::Redone,
                _ => History::New,
            };
            let start_rename = matches!(
                &request,
                FileOpRequest::CreateFolder { .. } | FileOpRequest::CreateFile { .. }
            );
            match run_file_op(request, owner) {
                Ok(outcome) => events.send(BgEvent::FileOpDone {
                    tab_id,
                    history,
                    start_rename,
                    outcome,
                }),
                Err(error) => events.send(BgEvent::FileOpFailed { error }),
            }
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Copying and moving must finish even if the window is closed.
    pub fn has_active_ops(&self) -> bool {
        self.active_ops.load(Ordering::SeqCst) > 0
    }
}

fn load_places() -> Places {
    Places {
        drives: drives::list_drives(),
        known: shell::get_known_folders(),
        quick: quick_access::list(),
        clouds: quick_access::cloud_folders(),
        new_types: shell::new_item_types(),
        bin_has_items: recycle_bin::has_items(),
    }
}

fn run_file_op(request: FileOpRequest, owner: Option<isize>) -> MicaResult<Outcome> {
    let created = |path: PathBuf| Outcome {
        undo: Some(UndoAction::Created(vec![path.clone()])),
        select: vec![path],
    };
    match request {
        FileOpRequest::Copy { sources, dest_dir } => ops::copy_items(&sources, &dest_dir),
        FileOpRequest::Move {
            sources,
            dest_dir,
            clear_clipboard,
        } => {
            let outcome = ops::move_items(&sources, &dest_dir)?;
            if let Some(sequence) = clear_clipboard {
                clear_clipboard_if_unchanged(sequence);
            }
            Ok(outcome)
        }
        FileOpRequest::Shortcuts { sources, dest_dir } => {
            ops::create_shortcuts(&sources, &dest_dir)
        }
        FileOpRequest::Rename(items) => ops::rename_items(&items, owner),
        FileOpRequest::Delete { paths, permanent } => {
            ops::delete_items(&paths, permanent, true, owner)
        }
        FileOpRequest::Restore(items) => ops::restore(&items, "Restore", owner),
        FileOpRequest::EmptyRecycleBin => recycle_bin::empty(owner).map(|()| Outcome::default()),
        FileOpRequest::CreateFolder { dir } => ops::create_folder(&dir, owner).map(created),
        FileOpRequest::CreateFile { dir, kind } => {
            let contents = kind.contents()?;
            ops::create_file(&dir, &kind.name, &kind.extension, &contents, owner).map(created)
        }
        FileOpRequest::Undo(action) | FileOpRequest::Redo(action) => ops::revert(action, owner),
    }
}

fn resolve_address(text: &str, current: &Path) -> Result<AddressTarget, String> {
    let text = text.trim().trim_matches('"').trim();
    if recycle_bin::is_address(text) {
        return Ok(AddressTarget::Folder(places::recycle_bin()));
    }
    if let Some(place) = places::from_name(text) {
        return Ok(AddressTarget::Folder(place));
    }
    let expanded = shell::expand_environment(text);
    let mut path = PathBuf::from(expanded.replace('/', r"\"));
    // "D:" means the drive, not whatever folder was last used on it.
    if expanded.len() == 2 && expanded.ends_with(':') {
        path.push(r"\");
    }
    let absolute = if path.is_absolute() || places::is_virtual(current) {
        path
    } else {
        current.join(path)
    };
    if absolute.is_absolute() {
        if places::is_network_server(&absolute) || absolute.is_dir() {
            return Ok(AddressTarget::Folder(tidy(&absolute)));
        }
        if absolute.is_file() {
            return Ok(AddressTarget::File(tidy(&absolute)));
        }
    }
    let directory = if places::is_virtual(current) {
        shell::user_profile().unwrap_or_default()
    } else {
        current.to_path_buf()
    };
    match shell::run_command(&expanded, &directory) {
        Ok(()) => Ok(AddressTarget::Launched),
        Err(_) => Err(format!(
            "Windows can't find '{text}'. Check the spelling and try again."
        )),
    }
}

/// Resolve "..", and use the real upper and lower case of the names.
fn tidy(path: &Path) -> PathBuf {
    let Ok(full) = path.canonicalize() else {
        return path.to_path_buf();
    };
    let text = full.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    let plain = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
    // Following a link would show a different place than the one that was typed.
    let has_dots = path
        .components()
        .any(|c| c == std::path::Component::ParentDir);
    if has_dots || crate::windows::com::same_path(&plain, path) {
        plain
    } else {
        path.components().collect()
    }
}

/// The beginning of a file, if it is text.
fn read_text(path: &Path) -> Option<String> {
    const LIMIT: u64 = 256 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = match bytes.as_slice() {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => {
            let units = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b));
            char::decode_utf16(units)
                .map(|c| c.unwrap_or('\u{FFFD}'))
                .collect()
        }
        rest if rest.contains(&0) => return None,
        rest => String::from_utf8_lossy(rest).into_owned(),
    };
    Some(text.replace('\t', "    "))
}
