// Without this, Windows opens a terminal next to the window.
#![windows_subsystem = "windows"]

mod app;
mod background;
mod config;
mod error;
mod filesystem;
mod theme;
mod ui;
mod windows;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let loaded = config::load_settings();
    // "mica C:\Some\Folder" opens that folder.
    let start = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .filter(|p| filesystem::places::is_virtual(p) || p.is_dir());

    match app::host::run(loaded, start) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            windows::window::show_start_error(&format!("Mica can't open its window.\n\n{error}"));
            ExitCode::FAILURE
        }
    }
}
