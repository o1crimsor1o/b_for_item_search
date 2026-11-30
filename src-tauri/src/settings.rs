//! Persists the selected folder, manual source, and diagnostic preferences.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    folder: Option<PathBuf>,
    source: Option<PathBuf>,
    #[serde(default)]
    verbose_import: bool,
}

pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("io.github.o1crimsor1o.inventoryviewer"))
}

// Closing the file releases the OS lock. Leave the lock file in place so
// future launches always lock the same file.
fn open_lock(name: &str) -> Result<fs::File, String> {
    let config = config_dir().ok_or("Could not resolve the app config directory")?;
    fs::create_dir_all(&config).map_err(|err| err.to_string())?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000);
    }
    let file = options
        .open(config.join(name))
        .map_err(|err| err.to_string())?;
    if !crate::import::regular(&file.metadata().map_err(|err| err.to_string())?) {
        return Err("Expected a regular lock file.".into());
    }
    Ok(file)
}

pub fn lock(name: &str) -> Result<fs::File, String> {
    let file = open_lock(name)?;
    file.lock().map_err(|err| err.to_string())?;
    Ok(file)
}

pub fn lock_instance() -> Result<fs::File, String> {
    let file = open_lock("instance.lock")
        .map_err(|err| format!("Could not check for another running instance: {err}"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(
            "B for Item Search is already running. Close the open GUI or TUI and try again.".into(),
        ),
        Err(std::fs::TryLockError::Error(err)) => Err(format!(
            "Could not check for another running instance: {err}"
        )),
    }
}

fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(SETTINGS_FILE))
}

/// Returns the remembered folder only if it still exists as a directory.
pub fn load_folder() -> Option<PathBuf> {
    let settings = read();
    settings.folder.filter(|folder| folder.is_dir())
}

pub fn save_folder(folder: &std::path::Path) -> Result<(), String> {
    let _guard = lock("settings.lock")?;
    let mut settings = read();
    settings.folder = Some(folder.to_path_buf());
    write(&settings)
}

fn write(settings: &Settings) -> Result<(), String> {
    let path = settings_path().ok_or("could not resolve the app config directory")?;
    let parent = path.parent().ok_or("invalid settings path")?;
    fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    use std::io::Write;
    let json = serde_json::to_string_pretty(settings).map_err(|err| err.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|err| err.to_string())?;
    writeln!(tmp, "{}\r", json.replace('\n', "\r\n")).map_err(|err| err.to_string())?;
    tmp.persist(path).map(|_| ()).map_err(|err| err.to_string())
}

fn read() -> Settings {
    settings_path()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn load_source() -> Option<PathBuf> {
    read().source
}

pub fn save_source(source: Option<PathBuf>) -> Result<(), String> {
    let _guard = lock("settings.lock")?;
    let mut settings = read();
    settings.source = source;
    write(&settings)
}

pub fn verbose_import() -> bool {
    read().verbose_import
}

pub fn set_verbose_import(enabled: bool) -> Result<(), String> {
    let _guard = lock("settings.lock")?;
    let mut settings = read();
    settings.verbose_import = enabled;
    write(&settings)
}
