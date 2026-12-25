//! Locations that are not folders on a disk. They travel through navigation and history as
//! paths that no real file can have.

use std::path::{Path, PathBuf};

const HOME: &str = "mica:home";
const THIS_PC: &str = "mica:this-pc";
const NETWORK: &str = "mica:network";
const RECYCLE_BIN: &str = "mica:recycle-bin";

pub fn home() -> PathBuf {
    PathBuf::from(HOME)
}

pub fn this_pc() -> PathBuf {
    PathBuf::from(THIS_PC)
}

pub fn network() -> PathBuf {
    PathBuf::from(NETWORK)
}

pub fn recycle_bin() -> PathBuf {
    PathBuf::from(RECYCLE_BIN)
}

pub fn is_home(path: &Path) -> bool {
    path.as_os_str() == HOME
}

pub fn is_this_pc(path: &Path) -> bool {
    path.as_os_str() == THIS_PC
}

pub fn is_network(path: &Path) -> bool {
    path.as_os_str() == NETWORK
}

pub fn is_recycle_bin(path: &Path) -> bool {
    path.as_os_str() == RECYCLE_BIN
}

/// Not a folder on disk: files cannot be created, pasted or dropped here.
pub fn is_virtual(path: &Path) -> bool {
    virtual_name(path).is_some()
}

pub fn virtual_name(path: &Path) -> Option<&'static str> {
    if is_home(path) {
        Some("Home")
    } else if is_this_pc(path) {
        Some("This PC")
    } else if is_network(path) {
        Some("Network")
    } else if is_recycle_bin(path) {
        Some("Recycle Bin")
    } else {
        None
    }
}

/// `\\server` without a share: Windows can only list these through the shell.
pub fn is_network_server(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\")
        .map(|rest| rest.trim_end_matches('\\'))
        .is_some_and(|rest| !rest.is_empty() && !rest.contains(['\\', '?', '.']))
}

/// Understand names typed into the address bar.
pub fn from_name(name: &str) -> Option<PathBuf> {
    match name.trim().to_lowercase().as_str() {
        "home" | "quick access" => Some(home()),
        "this pc" | "computer" | "my computer" => Some(this_pc()),
        "network" => Some(network()),
        _ => None,
    }
}
