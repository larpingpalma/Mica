use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Wait for a quiet moment, so unpacking an archive does not cause a reload per file...
const QUIET: Duration = Duration::from_millis(200);
/// ...but do not wait forever while something keeps writing.
const LONGEST_WAIT: Duration = Duration::from_millis(1200);

/// Watches the folder on screen for changes made by other programs.
pub struct DirectoryWatcher {
    watcher: RecommendedWatcher,
    watched: Option<PathBuf>,
    events: mpsc::Receiver<notify::Result<Event>>,
    first_change: Option<Instant>,
    last_change: Option<Instant>,
}

impl DirectoryWatcher {
    pub fn new(ctx: egui::Context) -> notify::Result<Self> {
        let (tx, events) = mpsc::channel();
        let watcher = RecommendedWatcher::new(
            move |event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            },
            Config::default(),
        )?;
        Ok(Self {
            watcher,
            watched: None,
            events,
            first_change: None,
            last_change: None,
        })
    }

    /// Switch to another folder, or stop watching.
    pub fn watch(&mut self, path: Option<&Path>) {
        if self.watched.as_deref() == path {
            return;
        }
        if let Some(old) = self.watched.take() {
            let _ = self.watcher.unwatch(&old);
        }
        while self.events.try_recv().is_ok() {}
        self.first_change = None;
        self.last_change = None;
        if let Some(path) = path
            && self
                .watcher
                .watch(path, RecursiveMode::NonRecursive)
                .is_ok()
        {
            self.watched = Some(path.to_path_buf());
        }
    }

    /// True once the folder changed and it is time to reload it. Otherwise returns how long to
    /// wait before asking again.
    pub fn poll(&mut self) -> Result<bool, Duration> {
        let now = Instant::now();
        while let Ok(event) = self.events.try_recv() {
            if event.is_ok_and(|e| matches!(e.kind, EventKind::Access(_))) {
                continue;
            }
            self.first_change.get_or_insert(now);
            self.last_change = Some(now);
        }
        let (Some(first), Some(last)) = (self.first_change, self.last_change) else {
            return Ok(false);
        };
        let due = (last + QUIET).min(first + LONGEST_WAIT);
        if now < due {
            return Err(due - now);
        }
        self.first_change = None;
        self.last_change = None;
        Ok(true)
    }
}
