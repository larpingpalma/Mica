use crate::config::settings::{AppSettings, FolderSort};
use crate::error::MicaResult;
use std::path::{Path, PathBuf};

pub fn settings_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Mica").join("settings.json"))
}

#[derive(Default, Clone)]
pub struct LoadedSettings {
    pub settings: AppSettings,
    /// Something the user should know, e.g. that a broken file was replaced.
    pub warning: Option<String>,
}

pub fn load_settings() -> LoadedSettings {
    settings_path().map_or_else(LoadedSettings::default, |path| load_settings_from(&path))
}

/// The sort orders in the settings file, which another Mica window may have changed.
pub fn saved_folder_sorts() -> Option<Vec<FolderSort>> {
    let contents = std::fs::read_to_string(settings_path()?).ok()?;
    let settings: AppSettings = serde_json::from_str(&contents).ok()?;
    Some(settings.folder_sorts)
}

/// Load settings. A file that cannot be read is kept as `settings.json.bak`, so nothing is
/// lost when the new settings are saved.
pub fn load_settings_from(path: &Path) -> LoadedSettings {
    let contents = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return LoadedSettings::default(),
        Err(e) => return replaced(path, &e.to_string()),
    };
    match serde_json::from_str(&contents) {
        Ok(settings) => LoadedSettings {
            settings,
            warning: None,
        },
        Err(e) => replaced(path, &e.to_string()),
    }
}

fn replaced(path: &Path, reason: &str) -> LoadedSettings {
    let backup = path.with_extension("json.bak");
    let kept = match std::fs::copy(path, &backup) {
        Ok(_) => format!(" The old file was kept as '{}'.", backup.display()),
        Err(_) => String::new(),
    };
    LoadedSettings {
        settings: AppSettings::default(),
        warning: Some(format!(
            "Your settings could not be read ({reason}), so Mica started with the defaults.{kept}"
        )),
    }
}

pub fn save_settings(settings: &AppSettings) -> MicaResult<()> {
    settings_path().map_or(Ok(()), |path| save_settings_to(settings, &path))
}

pub fn save_settings_to(settings: &AppSettings, path: &Path) -> MicaResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(settings)?;
    // Write next to it first, so a crash never leaves half a file.
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, json)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}
