use crate::app::actions::number_names;
use crate::app::keyboard::restore_text_clipboard;
use crate::app::state::{LoadKind, TabState};
use crate::config::persistence::{load_settings_from, save_settings_to};
use crate::config::settings::AppSettings;
use crate::filesystem::directory::{default_sort, read_directory, sort_entries};
use crate::filesystem::metadata::{FileEntry, SortColumn, SortConfig, ViewMode, build_file_entry};
use crate::filesystem::navigation::{
    autocomplete_path, build_breadcrumbs, folder_display_name, nearest_existing, parent_directory,
};
use crate::filesystem::places;
use crate::filesystem::search::{matches_query, search_directories};
use crate::ui::dialogs::ask;
use crate::ui::file_view::find_typed;
use crate::windows::com::ComApartment;
use crate::windows::drag_drop::{DropKind, choose_effect};
use crate::windows::file_operations::{self as ops, UndoAction, unique_path};
use crate::windows::format::{byte_size, compare_names, type_name};
use crate::windows::recycle_bin;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A folder that is removed at the end of the test, even if the test fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let name = format!("mica_test_{label}_{}_{nanos}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        // The temp folder may be given in its short form, but the shell answers in the long one.
        let long = dir.canonicalize().expect("resolve temp dir");
        let long = long.to_string_lossy();
        Self(PathBuf::from(long.trim_start_matches(r"\\?\")))
    }

    fn file(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, contents).expect("write file");
        path
    }

    fn folder(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir(&path).expect("create folder");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn entry(path: &Path) -> FileEntry {
    let metadata = path.symlink_metadata().expect("metadata");
    build_file_entry(path.to_path_buf(), &metadata)
}

fn tab_with(dir: &TempDir, names: &[&str]) -> TabState {
    let mut tab = TabState::new(1, dir.0.clone(), SortConfig::default(), ViewMode::Details);
    for name in names {
        tab.entries.push(entry(&dir.file(name, name)));
    }
    tab
}

fn names(entries: &[FileEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

// ---- Names, sizes and paths --------------------------------------------------------------

#[test]
fn names_sort_like_in_explorer() {
    let compare = |a: &str, b: &str| {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        compare_names(&wide(a), &wide(b))
    };
    assert_eq!(compare("file2.txt", "file10.txt"), Ordering::Less);
    assert_eq!(compare("file10.txt", "file2.txt"), Ordering::Greater);
    assert_eq!(compare("item1", "ITEM1"), Ordering::Equal);
    assert_eq!(compare("abc", "abd"), Ordering::Less);
}

#[test]
fn sizes_have_units() {
    assert!(byte_size(0).starts_with('0'));
    assert!(byte_size(512).starts_with("512"));
    assert!(byte_size(1024).ends_with("KB"));
    assert!(byte_size(5 * 1024 * 1024 * 1024).ends_with("GB"));
}

#[test]
fn types_have_names() {
    assert!(!type_name("txt", false).is_empty());
    assert!(!type_name("", true).is_empty());
    assert_ne!(type_name("txt", false), type_name("", true));
}

#[test]
fn breadcrumbs_start_at_this_pc() {
    let path = Path::new(r"C:\Users\Demo\Documents");
    let crumbs = build_breadcrumbs(path);
    assert_eq!(crumbs.len(), 5);
    assert_eq!(crumbs[0].path, places::this_pc());
    assert_eq!(crumbs[1].path, Path::new(r"C:\"));
    assert_eq!(crumbs[4].label, "Documents");
    assert_eq!(folder_display_name(path), "Documents");
}

#[test]
fn going_up_ends_at_a_virtual_place() {
    let up = |p: &str| parent_directory(Path::new(p));
    assert_eq!(up(r"C:\Users\Demo"), Some(PathBuf::from(r"C:\Users")));
    assert_eq!(up(r"C:\"), Some(places::this_pc()));
    assert_eq!(parent_directory(&places::this_pc()), None);
    assert_eq!(parent_directory(&places::home()), None);
}

#[test]
fn deleted_folders_lead_to_the_closest_one_left() {
    let dir = TempDir::new("nearest");
    assert_eq!(nearest_existing(&dir.0.join(r"gone\deeper")), dir.0);
}

#[test]
fn addresses_are_completed() {
    let dir = TempDir::new("complete");
    dir.folder("Alpha");
    dir.folder("Alps");
    dir.folder("Beta");
    dir.file("Alpha.txt", "");
    let typed = dir.0.join("al").display().to_string();
    let found = autocomplete_path(&typed);
    assert_eq!(found.len(), 2, "{found:?}");
}

// ---- Folders and search ------------------------------------------------------------------

#[test]
fn folders_come_first_and_directions_reverse() {
    let dir = TempDir::new("sort");
    dir.file("a10.txt", "1");
    dir.file("a2.txt", "22");
    dir.folder("z");
    let mut entries = read_directory(&dir.0, true).expect("read");
    let day = |days: u64| Some(UNIX_EPOCH + Duration::from_secs(days * 86_400));
    for entry in &mut entries {
        let (modified, created) = match entry.name.as_str() {
            "z" => (2, 3),
            "a2.txt" => (3, 1),
            _ => (1, 2),
        };
        entry.modified = day(modified);
        entry.created = day(created);
    }
    for (column, ascending, expected) in [
        // Folders lead, and end up at the bottom when the order is reversed.
        (SortColumn::Name, true, ["z", "a2.txt", "a10.txt"]),
        (SortColumn::Name, false, ["a10.txt", "a2.txt", "z"]),
        (SortColumn::Size, true, ["z", "a10.txt", "a2.txt"]),
        (SortColumn::Size, false, ["a2.txt", "a10.txt", "z"]),
        (SortColumn::Type, true, ["z", "a2.txt", "a10.txt"]),
        (SortColumn::Type, false, ["z", "a2.txt", "a10.txt"]),
        // Only the date counts.
        (SortColumn::DateModified, true, ["a10.txt", "z", "a2.txt"]),
        (SortColumn::DateModified, false, ["a2.txt", "z", "a10.txt"]),
        (SortColumn::DateCreated, true, ["a2.txt", "a10.txt", "z"]),
        (SortColumn::DateCreated, false, ["z", "a10.txt", "a2.txt"]),
    ] {
        sort_entries(&mut entries, SortConfig { column, ascending });
        assert_eq!(names(&entries), expected, "{column:?} {ascending}");
    }
}

#[test]
fn downloads_start_with_the_newest_and_folders_keep_their_order() {
    let newest = SortConfig {
        column: SortColumn::DateCreated,
        ascending: false,
    };
    let by_name = SortConfig::default();
    let downloads = Path::new(r"D:\Me\Downloads");
    let sort = |folder: &str| default_sort(Path::new(folder), Some(downloads));
    assert_eq!(sort(r"D:\Me\Downloads"), newest);
    assert_eq!(sort(r"d:\me\downloads\Unpacked\Deep"), newest);
    assert_eq!(sort(r"D:\Me\Downloads 2"), by_name);
    assert_eq!(sort(r"D:\Me"), by_name);
    assert_eq!(default_sort(downloads, None), by_name);

    let mut settings = AppSettings::default();
    let real = crate::windows::shell::downloads().expect("Downloads");
    assert_eq!(settings.sort_in(&real), newest);
    let folder = Path::new(r"C:\Some\Folder");
    settings.remember_sort(folder, newest);
    settings.remember_sort(&real, by_name);
    assert_eq!(settings.sort_in(Path::new(r"c:\some\folder")), newest);
    assert_eq!(settings.sort_in(Path::new(r"C:\Some")), by_name);
    assert_eq!(settings.sort_in(&real), by_name);

    let dir = TempDir::new("sorts");
    let file = dir.0.join("settings.json");
    save_settings_to(&settings, &file).expect("save");
    assert_eq!(load_settings_from(&file).settings, settings);

    // Nothing is kept for a folder that is back to normal.
    settings.remember_sort(folder, by_name);
    settings.remember_sort(&real, newest);
    assert!(settings.folder_sorts.is_empty());
}

#[test]
fn missing_folders_are_reported() {
    let dir = TempDir::new("missing");
    assert!(read_directory(&dir.0.join("nope"), true).is_err());
}

#[test]
fn junctions_are_folders() {
    let dir = TempDir::new("junction");
    let target = dir.folder("target");
    let link = dir.0.join("link");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .is_ok_and(|o| o.status.success());
    assert!(made, "could not create a junction");
    assert!(entry(&link).is_dir);
}

#[test]
fn search_understands_words_and_wildcards() {
    assert!(matches_query("Holiday Photos 2024.zip", "photos holiday"));
    assert!(!matches_query("Holiday.zip", "photos"));
    assert!(matches_query("report.PDF", "*.pdf"));
    assert!(matches_query("img_01.png", "img_??.png"));
    assert!(!matches_query("img_001.png", "img_??.png"));
    assert!(matches_query("abcabc", "*abc"));
}

#[test]
fn search_looks_into_subfolders() {
    let dir = TempDir::new("search");
    let sub = dir.folder("sub");
    std::fs::write(sub.join("needle.rs"), "").expect("write");
    dir.file("other.rs", "");
    let mut found = Vec::new();
    let cancel = AtomicBool::new(false);
    let roots = [dir.0.clone()];
    search_directories(&roots, "needle", true, &cancel, |batch| found.extend(batch));
    assert_eq!(names(&found), ["needle.rs"]);

    found.clear();
    let cancel = AtomicBool::new(true);
    search_directories(&roots, "needle", true, &cancel, |batch| found.extend(batch));
    assert!(found.is_empty(), "a cancelled search must stop");
}

// ---- Tabs --------------------------------------------------------------------------------

#[test]
fn selection_counts_items_and_bytes() {
    let dir = TempDir::new("selection");
    let mut tab = tab_with(&dir, &["a", "bbb", "cc"]);
    tab.select_single(0);
    assert_eq!((tab.selected_count, tab.selected_bytes), (1, 1));
    tab.toggle_select(2);
    assert_eq!((tab.selected_count, tab.selected_bytes), (2, 3));
    tab.toggle_select(2);
    assert_eq!(tab.selected_count, 1);
    tab.select_single(0);
    tab.select_range(2, false);
    assert_eq!((tab.selected_count, tab.selected_bytes), (3, 6));
    tab.select_range(1, false);
    assert_eq!(tab.selected_count, 2, "the range shrinks from the anchor");
    tab.invert_selection();
    assert_eq!(tab.selected_paths(), [dir.0.join("cc")]);
    tab.clear_selection();
    assert_eq!((tab.selected_count, tab.selected_bytes), (0, 0));
}

#[test]
fn selection_survives_sorting_and_reloading() {
    let dir = TempDir::new("reload");
    let mut tab = tab_with(&dir, &["a", "b", "c"]);
    tab.select_single(1);
    tab.sort.ascending = false;
    tab.sort_entries();
    assert_eq!(tab.selected_paths(), [dir.0.join("b")]);

    tab.begin_loading(LoadKind::Reload);
    assert_eq!(
        tab.entries.len(),
        3,
        "the old list stays until the new one is there"
    );
    tab.add_entries(vec![entry(&dir.0.join("b")), entry(&dir.0.join("c"))]);
    assert_eq!(tab.entries.len(), 3);
    assert!(!tab.finish_loading());
    assert_eq!(names(&tab.entries), ["c", "b"]);
    assert_eq!(tab.selected_paths(), [dir.0.join("b")]);

    tab.begin_loading(LoadKind::Reload);
    tab.add_entries(vec![entry(&dir.0.join("c"))]);
    let _ = tab.finish_loading();
    assert_eq!(
        tab.selected_count, 0,
        "items that are gone are not selected"
    );
}

#[test]
fn history_goes_back_and_forward() {
    let dir = TempDir::new("history");
    let mut tab = tab_with(&dir, &["a"]);
    let (one, two) = (dir.0.join("one"), dir.0.join("two"));
    tab.search_text = "x".into();
    tab.search_query = Some("x".into());
    tab.go_to(one.clone());
    assert!(
        tab.search_query.is_none(),
        "leaving a folder ends the search"
    );
    tab.go_to(two.clone());
    assert!(tab.go_back(2));
    assert_eq!(tab.path, dir.0);
    assert!(tab.go_forward(1));
    assert_eq!(tab.path, one);
    assert!(tab.go_forward(1));
    assert_eq!(tab.path, two);
    assert!(!tab.go_forward(1));
    assert!(tab.go_back(1));
    tab.go_to(dir.0.clone());
    assert!(
        tab.forward.is_empty(),
        "going elsewhere drops the way forward"
    );
    assert_eq!(
        tab.pending_select,
        [one],
        "going up selects where we came from"
    );
}

#[test]
fn typing_finds_names() {
    let dir = TempDir::new("typing");
    let tab = tab_with(&dir, &["Alpha", "apple", "Aardvark", "beta"]);
    let find = |typed, focus| find_typed(&tab.entries, typed, focus);
    assert_eq!(find("b", None), Some(3));
    assert_eq!(find("ap", Some(0)), Some(1));
    assert_eq!(
        find("a", Some(0)),
        Some(1),
        "the same letter again moves on"
    );
    assert_eq!(find("aa", Some(0)), Some(2));
    assert_eq!(find("x", Some(0)), None);
}

#[test]
fn renaming_several_files_numbers_them() {
    let dir = TempDir::new("numbers");
    let tab = tab_with(&dir, &["a.txt", "b.jpg"]);
    let folder = entry(&dir.folder("c.d"));
    let items = number_names(&tab.entries[0], &[&tab.entries[1], &folder], "new.txt");
    let new: Vec<&str> = items.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(new, ["new (1).txt", "new (2).jpg", "new (3)"]);
}

#[test]
fn clipboard_keys_reach_text_fields() {
    use egui::{Event, Key, Modifiers};
    let key = |key, modifiers| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let mut events = vec![
        key(Key::C, Modifiers::COMMAND | Modifiers::CTRL),
        key(Key::Delete, Modifiers::SHIFT),
        key(Key::C, Modifiers::NONE),
        key(Key::C, Modifiers::COMMAND | Modifiers::SHIFT),
    ];
    let untouched = events[2..].to_vec();
    restore_text_clipboard(&mut events);
    assert_eq!(events[..2], [Event::Copy, Event::Cut]);
    assert_eq!(events[2..], untouched);
}

// ---- File operations ---------------------------------------------------------------------

#[test]
fn new_items_get_free_names() {
    let dir = TempDir::new("unique");
    let _com = ComApartment::new();
    let first = ops::create_folder(&dir.0, None).expect("first");
    let second = ops::create_folder(&dir.0, None).expect("second");
    assert_eq!(first, dir.0.join("New folder"));
    assert_eq!(second, dir.0.join("New folder (2)"));
    let file = ops::create_file(&dir.0, "Text Document", "txt", b"hi", None).expect("file");
    assert_eq!(std::fs::read(&file).expect("read"), b"hi");
    let base = file
        .file_stem()
        .expect("stem")
        .to_string_lossy()
        .into_owned();
    assert_ne!(unique_path(&dir.0, &base, Some("txt")), file);
}

#[test]
fn copies_and_moves_can_be_undone() {
    let dir = TempDir::new("copy_move");
    let _com = ComApartment::new();
    let source = dir.file("a.txt", "text");
    let dest = dir.folder("dest");

    let copied = ops::copy_items(std::slice::from_ref(&source), &dest).expect("copy");
    assert_eq!(copied.select, [dest.join("a.txt")]);
    assert!(source.exists() && dest.join("a.txt").exists());
    let undone = ops::revert(copied.undo.expect("undo"), None).expect("undo copy");
    assert!(source.exists() && !dest.join("a.txt").exists());
    // Do not leave test files in the Recycle Bin.
    let redone = ops::revert(undone.undo.expect("redo"), None).expect("redo copy");
    assert_eq!(redone.select, [dest.join("a.txt")]);
    std::fs::remove_file(dest.join("a.txt")).expect("remove copy");

    let twin = ops::copy_items(std::slice::from_ref(&source), &dir.0).expect("copy in place");
    assert_ne!(twin.select[0], source);
    assert!(twin.select[0].exists());

    let moved = ops::move_items(std::slice::from_ref(&source), &dest).expect("move");
    assert!(!source.exists() && dest.join("a.txt").exists());
    ops::revert(moved.undo.expect("undo"), None).expect("undo move");
    assert!(source.exists() && !dest.join("a.txt").exists());
}

#[test]
fn renames_can_be_undone() {
    let dir = TempDir::new("rename");
    let _com = ComApartment::new();
    let old = dir.file("old.txt", "");
    let renamed = ops::rename_items(&[(old.clone(), "new.txt".into())], None).expect("rename");
    assert!(!old.exists() && dir.0.join("new.txt").exists());
    assert_eq!(renamed.select, [dir.0.join("new.txt")]);
    ops::revert(renamed.undo.expect("undo"), None).expect("undo");
    assert!(old.exists() && !dir.0.join("new.txt").exists());
}

#[test]
fn deleted_files_come_back_from_the_recycle_bin() {
    let dir = TempDir::new("recycle");
    let _com = ComApartment::new();
    let file = dir.file("precious.txt", "do not lose me");
    let paths = [file.clone()];
    let deleted = ops::delete_items(&paths, false, false, None).expect("delete");
    assert!(!file.exists());
    let undo = deleted.undo.expect("the file went to the Recycle Bin");
    assert!(matches!(undo, UndoAction::Recycled(_)));
    ops::revert(undo, None).expect("restore");
    assert_eq!(
        std::fs::read_to_string(&file).expect("read"),
        "do not lose me"
    );
}

/// Only the entries that came from `dir`: the rest belongs to whoever runs the tests.
fn deleted_from(dir: &TempDir) -> Vec<FileEntry> {
    let mut entries = read_directory(&places::recycle_bin(), false).expect("read Recycle Bin");
    let folder = dir.0.display().to_string();
    entries.retain(|e| {
        let from = e.recycled.as_ref().map(|r| r.folder.to_lowercase());
        from == Some(folder.to_lowercase())
    });
    entries
}

#[test]
fn recycle_bin_lists_restores_and_deletes_for_good() {
    let dir = TempDir::new("bin");
    let _com = ComApartment::new();
    let folder = dir.folder("Photos");
    std::fs::write(folder.join("inside.txt"), "12345").expect("write");
    let paths = [
        dir.file("report.txt", "keep"),
        dir.file("junk.txt", "gone"),
        folder,
    ];
    ops::delete_items(&paths, false, false, None).expect("delete");

    let mut entries = deleted_from(&dir);
    sort_entries(&mut entries, SortConfig::default());
    assert_eq!(names(&entries), ["junk.txt", "Photos", "report.txt"]);
    assert!(entries[1].is_dir);
    assert_eq!(
        entries[1].size, 5,
        "the size of a folder is what it contains"
    );
    assert_eq!(entries[2].extension, "txt");
    for entry in &entries {
        assert!(recycle_bin::is_stored(&entry.path));
        assert!(entry.recycled.as_ref().is_some_and(|r| r.deleted.is_some()));
    }

    let mut tab = TabState::new(
        1,
        places::recycle_bin(),
        SortConfig::default(),
        ViewMode::Details,
    );
    tab.entries = entries;
    assert_eq!(
        tab.items_to_restore().len(),
        3,
        "everything without a selection"
    );
    tab.select_single(2);
    tab.start_rename(true);
    assert!(tab.rename.is_none(), "deleted items cannot be renamed");
    let restored = ops::restore(&tab.items_to_restore(), "Restore", None).expect("restore");
    assert_eq!(restored.undo.map(|u| u.label()), Some("Restore"));
    assert_eq!(std::fs::read_to_string(&paths[0]).expect("read"), "keep");
    assert!(!paths[1].exists());

    let left: Vec<PathBuf> = deleted_from(&dir).into_iter().map(|e| e.path).collect();
    assert_eq!(left.len(), 2);
    ops::delete_items(&left, true, false, None).expect("delete for good");
    assert!(deleted_from(&dir).is_empty());
    for path in left {
        let info = recycle_bin::info_file(&path).expect("name");
        assert!(!path.exists() && !info.exists());
    }
}

#[test]
fn recycle_bin_information_is_read_from_both_formats() {
    let build = |version: u64, path: &str| {
        let mut bytes = Vec::new();
        for number in [version, 42, 116_444_736_000_000_000 + 10_000_000] {
            bytes.extend(number.to_le_bytes());
        }
        let mut units: Vec<u16> = path.encode_utf16().chain([0]).collect();
        if version == 1 {
            units.resize(260, 0);
        } else {
            bytes.extend((units.len() as u32).to_le_bytes());
        }
        bytes.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        bytes
    };
    let second = UNIX_EPOCH + std::time::Duration::from_secs(1);
    let path = r"C:\Users\Zoë\日本.txt";
    for version in [1, 2] {
        let info = recycle_bin::parse_info(&build(version, path));
        assert_eq!(info, Some((PathBuf::from(path), 42, Some(second))));
    }
    assert_eq!(recycle_bin::parse_info(&build(3, path)), None);
    assert_eq!(recycle_bin::parse_info(&build(2, path)[..20]), None);
    assert_eq!(recycle_bin::parse_info(&[]), None);
}

#[test]
fn questions_wait_for_an_answer() {
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
    let answer = |events: Vec<Vec<Event>>| {
        let ctx = egui::Context::default();
        crate::theme::fonts::install_system_fonts(&ctx);
        let colors =
            crate::theme::ThemeColors::resolve(crate::theme::ThemeMode::Dark, Default::default());
        let mut result = None;
        for events in [vec![], vec![]].into_iter().chain(events) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = ui.ctx().clone();
                result = result.or(ask(&ctx, "Title", "Text", "Delete", &colors));
            });
            output.textures_delta.clear();
        }
        result
    };
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let click = |pos| {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![
            vec![Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
        ]
    };
    assert_eq!(answer(vec![]), None);
    assert_eq!(answer(vec![vec![key(Key::Enter)]]), Some(true));
    assert_eq!(answer(vec![vec![key(Key::Escape)]]), Some(false));
    // The buttons sit at the right end, "Cancel" last.
    let hits: Vec<_> = (0..15)
        .map(|i| answer(click(pos2(420.0 + 20.0 * i as f32, 340.0))))
        .collect();
    assert!(hits.contains(&Some(true)) && hits.contains(&Some(false)));
    let yes = hits.iter().rposition(|h| *h == Some(true));
    let no = hits.iter().position(|h| *h == Some(false));
    assert!(yes < no, "{hits:?}");
}

#[test]
fn recycle_bin_opens_by_name() {
    let _com = ComApartment::new();
    for text in ["Recycle Bin", " recycle bin", "shell:RecycleBinFolder"] {
        assert!(recycle_bin::is_address(text), "{text}");
    }
    assert!(!recycle_bin::is_address("recycle"));
    let stored = |p: &str| recycle_bin::is_stored(Path::new(p));
    assert!(stored(r"C:\$Recycle.Bin\S-1-5-21\$RABC123.txt"));
    assert!(!stored(r"C:\$Recycle.Bin\S-1-5-21\$RABC123\inside.txt"));
    assert!(!stored(r"C:\Users\me\$RABC123.txt"));
    let files = [PathBuf::from(r"D:\a.txt")];
    let drop = choose_effect(&files, &places::recycle_bin(), true, false, false);
    assert_eq!(drop, Some(DropKind::Move));
}

#[test]
fn drops_move_within_a_drive_and_copy_between_drives() {
    let files = [PathBuf::from(r"C:\a\file.txt")];
    let drop =
        |dest: &str, ctrl, shift, alt| choose_effect(&files, Path::new(dest), ctrl, shift, alt);
    assert_eq!(drop(r"C:\b", false, false, false), Some(DropKind::Move));
    assert_eq!(drop(r"D:\b", false, false, false), Some(DropKind::Copy));
    assert_eq!(drop(r"D:\b", false, true, false), Some(DropKind::Move));
    assert_eq!(drop(r"C:\b", true, false, false), Some(DropKind::Copy));
    assert_eq!(drop(r"C:\b", false, false, true), Some(DropKind::Shortcut));
    assert_eq!(drop(r"C:\a", false, false, false), None, "already there");
    assert_eq!(drop(r"C:\a", true, false, false), Some(DropKind::Copy));
    let folder = [PathBuf::from(r"C:\a")];
    let inside = choose_effect(&folder, Path::new(r"C:\a\b"), true, false, false);
    assert_eq!(inside, None, "a folder does not fit into itself");
}

// ---- Settings and system -----------------------------------------------------------------

#[test]
fn settings_are_saved_and_broken_files_kept() {
    let dir = TempDir::new("settings");
    let file = dir.0.join("settings.json");
    let settings = AppSettings {
        sidebar_width: 275.0,
        show_hidden: true,
        ..Default::default()
    };
    save_settings_to(&settings, &file).expect("save");
    let loaded = load_settings_from(&file);
    assert!(loaded.warning.is_none());
    assert_eq!(loaded.settings, settings);

    std::fs::write(&file, "{ not valid json").expect("write");
    let broken = load_settings_from(&file);
    assert!(broken.warning.is_some());
    assert_eq!(broken.settings, AppSettings::default());
    let backup = std::fs::read_to_string(dir.0.join("settings.json.bak"));
    assert_eq!(backup.expect("backup"), "{ not valid json");
}

#[test]
fn windows_reports_drives_and_folders() {
    let _com = ComApartment::new();
    assert!(!crate::filesystem::drives::list_drives().is_empty());
    assert!(!crate::windows::shell::get_known_folders().is_empty());
    assert!(!crate::windows::shell::new_item_types().is_empty());
}

#[test]
fn app_icon_assets_are_written() {
    let assets = Path::new("assets");
    crate::ui::app_icon::write_icon_assets(assets).expect("write icons");
    assert!(assets.join("mica.png").exists());
    let ico = std::fs::metadata(assets.join("mica.ico")).expect("ico");
    assert!(ico.len() > 1000, "expected an icon with several sizes");
}

#[test]
fn icons_have_soft_edges() {
    use crate::windows::shell_image::{THIS_PC, is_straight, load};
    // Half transparent orange, before and after multiplying.
    assert!(is_straight(&[0, 0, 0, 0, 255, 128, 0, 128]));
    assert!(!is_straight(&[0, 0, 0, 0, 128, 64, 0, 128]));

    let _com = crate::windows::com::ComApartment::new();
    for px in [16, 20, 32, 48, 96, 256] {
        let image = load(&THIS_PC, Path::new(""), px, false).expect("icon");
        assert_eq!(image.resolution(), [px as usize; 2]);
        // Anything brighter than its opacity would shine through as a hard edge.
        let is_wrong = |c: &egui::Color32| c.r().max(c.g()).max(c.b()) > c.a();
        assert_eq!(image.pixels().iter().filter(|c| is_wrong(c)).count(), 0);
        assert!(image.pixels().iter().any(|c| (1..255).contains(&c.a())));
    }
}

#[test]
fn motion_starts_fast_and_ends() {
    use crate::theme::motion::ease;
    assert_eq!(ease(0.0, 0.2), 0.0);
    assert!(ease(0.1, 0.2) > 0.8);
    assert_eq!(ease(0.2, 0.2), 1.0);
    // Without animation effects everything is there at once.
    assert_eq!(ease(0.0, 0.0), 1.0);
}
