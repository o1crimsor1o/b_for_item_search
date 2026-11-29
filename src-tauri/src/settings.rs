//! Persists the last chosen dump folder. This is the only file the app writes.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    folder: Option<PathBuf>,
    source: Option<PathBuf>,
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join(SETTINGS_FILE))
}

/// Returns the remembered folder only if it still exists as a directory.
pub fn load_folder(app: &AppHandle) -> Option<PathBuf> {
    let settings = read(app);
    settings.folder.filter(|folder| folder.is_dir())
}

pub fn save_folder(app: &AppHandle, folder: &std::path::Path) -> Result<(), String> {
    let mut settings = read(app);
    settings.folder = Some(folder.to_path_buf());
    write(app, &settings)
}

fn write(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app).ok_or("could not resolve the app config directory")?;
    let parent = path.parent().ok_or("invalid settings path")?;
    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    use std::io::Write;
    let json = serde_json::to_string_pretty(settings).map_err(|err| err.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|err| err.to_string())?;
    writeln!(tmp, "{}\r", json.replace('\n', "\r\n")).map_err(|err| err.to_string())?;
    tmp.persist(path).map(|_| ()).map_err(|err| err.to_string())
}

fn read(app: &AppHandle) -> Settings {
    settings_path(app)
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn load_source(app: &AppHandle) -> Option<PathBuf> {
    read(app).source
}

pub fn save_source(app: &AppHandle, source: Option<PathBuf>) -> Result<(), String> {
    let mut settings = read(app);
    settings.source = source;
    write(app, &settings)
}
