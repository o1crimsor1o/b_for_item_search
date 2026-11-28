//! Persists the last chosen dump folder. This is the only file the app writes.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    folder: Option<PathBuf>,
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join(SETTINGS_FILE))
}

/// Returns the remembered folder only if it still exists as a directory.
pub fn load_folder(app: &AppHandle) -> Option<PathBuf> {
    let bytes = fs::read(settings_path(app)?).ok()?;
    let settings: Settings = serde_json::from_slice(&bytes).ok()?;
    settings.folder.filter(|folder| folder.is_dir())
}

pub fn save_folder(app: &AppHandle, folder: &std::path::Path) -> Result<(), String> {
    let path = settings_path(app).ok_or("could not resolve the app config directory")?;
    let parent = path.parent().ok_or("invalid settings path")?;
    fs::create_dir_all(parent).map_err(|err| err.to_string())?;

    let settings = Settings {
        folder: Some(folder.to_path_buf()),
    };
    let json = serde_json::to_vec_pretty(&settings).map_err(|err| err.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|err| err.to_string())?;
    fs::rename(&tmp, &path).map_err(|err| err.to_string())
}
