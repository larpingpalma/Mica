use crate::filesystem::directory::is_visible;
use crate::filesystem::metadata::{FileEntry, build_file_entry};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MAX_RESULTS: usize = 10_000;

/// Every word must appear in the name. `*` and `?` work as wildcards.
pub fn matches_query(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    let query = query.to_lowercase();
    if query.contains(['*', '?']) {
        let name: Vec<char> = name.chars().collect();
        let pattern: Vec<char> = query.trim().chars().collect();
        return wildcard_match(&name, &pattern);
    }
    query.split_whitespace().all(|word| name.contains(word))
}

fn wildcard_match(name: &[char], pattern: &[char]) -> bool {
    let (mut n, mut p) = (0, 0);
    let mut last_star = None;
    while n < name.len() {
        match pattern.get(p) {
            Some('*') => {
                last_star = Some((p, n));
                p += 1;
            }
            Some(&c) if c == '?' || c == name[n] => {
                p += 1;
                n += 1;
            }
            _ => match last_star {
                // Let the last star swallow one more character and try again.
                Some((star, from)) => {
                    last_star = Some((star, from + 1));
                    p = star + 1;
                    n = from + 1;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Search folder by folder, so the closest matches come first.
pub fn search_directories(
    roots: &[PathBuf],
    query: &str,
    show_hidden: bool,
    cancel: &AtomicBool,
    mut on_batch: impl FnMut(Vec<FileEntry>),
) {
    let mut queue: VecDeque<PathBuf> = roots.iter().cloned().collect();
    let mut batch = Vec::new();
    let mut found = 0;
    let mut last_batch = Instant::now();

    'folders: while let Some(dir) = queue.pop_front() {
        let Ok(items) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in items.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let Ok(metadata) = item.metadata() else {
                continue;
            };
            let matches = matches_query(&item.file_name().to_string_lossy(), query);
            // Following links could lead in circles.
            let descend = metadata.is_dir();
            if !matches && !descend {
                continue;
            }
            let entry = build_file_entry(item.path(), &metadata);
            if !is_visible(&entry, show_hidden) {
                continue;
            }
            if descend {
                queue.push_back(entry.path.clone());
            }
            if matches {
                batch.push(entry);
                found += 1;
                if found >= MAX_RESULTS {
                    break 'folders;
                }
            }
        }
        if !batch.is_empty() && last_batch.elapsed() > Duration::from_millis(120) {
            on_batch(std::mem::take(&mut batch));
            last_batch = Instant::now();
        }
    }
    if !batch.is_empty() && !cancel.load(Ordering::Relaxed) {
        on_batch(batch);
    }
}
