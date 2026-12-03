//! Persists the selected folder, manual source, and diagnostic preferences.

use std::path::PathBuf;
use std::{fs, io::Read};

use serde::{Deserialize, Serialize};

const SETTINGS_FILE: &str = "settings.json";
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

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

fn prepare_config_dir(config: &std::path::Path) -> Result<(), String> {
    fs::create_dir_all(config).map_err(|err| err.to_string())?;
    if !crate::import::directory(&fs::symlink_metadata(config).map_err(|err| err.to_string())?) {
        return Err(
            "The Item Search settings folder must be a regular folder, without a link.".into(),
        );
    }
    Ok(())
}

// Closing the file releases the OS lock. Leave the lock file in place so
// future launches always lock the same file.
fn open_lock(name: &str) -> Result<fs::File, String> {
    let config = config_dir().ok_or("Could not resolve the app config directory")?;
    prepare_config_dir(&config)?;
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
            "B for Brahmin Item Search is already running. Close the open GUI or TUI and try again.".into(),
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
    prepare_config_dir(parent)?;
    use std::io::Write;
    let json = serde_json::to_string_pretty(settings).map_err(|err| err.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|err| err.to_string())?;
    writeln!(tmp, "{}\r", json.replace('\n', "\r\n")).map_err(|err| err.to_string())?;
    tmp.persist(path).map(|_| ()).map_err(|err| err.to_string())
}

fn read() -> Settings {
    settings_path()
        .and_then(|path| read_settings(&path))
        .unwrap_or_default()
}

fn read_settings(path: &std::path::Path) -> Option<Settings> {
    let parent = fs::symlink_metadata(path.parent()?).ok()?;
    if !crate::import::directory(&parent) {
        return None;
    }
    let mut bytes = Vec::new();
    crate::import::open_regular(path)
        .ok()?
        .take(MAX_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn settings_read_checks_file_folder_and_size() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(SETTINGS_FILE);
        fs::write(&path, br#"{"verbose_import":true}"#).unwrap();
        assert!(read_settings(&path).unwrap().verbose_import);
        let link = folder.path().join("linked.json");
        symlink(&path, &link).unwrap();
        assert!(read_settings(&link).is_none());
        let linked_folder = folder.path().join("linked");
        symlink(folder.path(), &linked_folder).unwrap();
        assert!(prepare_config_dir(&linked_folder).is_err());
        assert!(read_settings(&linked_folder.join(SETTINGS_FILE)).is_none());
        fs::write(&path, vec![b' '; MAX_SETTINGS_BYTES as usize + 1]).unwrap();
        assert!(read_settings(&path).is_none());
    }
}
