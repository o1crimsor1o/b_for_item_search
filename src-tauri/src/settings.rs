//! Persists the selected folder, manual source, and diagnostic preferences.
//!
//! Settings live in `settings.json` in the app config directory, which keeps
//! the original `io.github.o1crimsor1o.inventoryviewer` name so existing
//! installs retain their settings. Writes are atomic, CRLF-terminated, and
//! serialized across processes by `settings.lock`. This module also owns the
//! named OS file locks other modules use, including the single-instance lock
//! shared by the GUI and the TUI.

use std::path::PathBuf;
use std::{fs, io::Read};

use serde::{Deserialize, Serialize};

/// File name of the settings document inside [`config_dir`].
const SETTINGS_FILE: &str = "settings.json";
/// Largest settings file read; anything bigger is treated as absent.
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// The persisted settings document.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    /// Dumps folder chosen by the user.
    folder: Option<PathBuf>,
    /// Manually chosen extractor file; `None` means Steam auto-detection.
    source: Option<PathBuf>,
    /// Whether import failures log field-level validation detail.
    #[serde(default)]
    verbose_import: bool,
}

/// Returns the app config directory, or `None` when the platform has none.
pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("io.github.o1crimsor1o.inventoryviewer"))
}

/// Creates `config` if needed and checks that it is a real directory, not a
/// link.
///
/// # Errors
///
/// Returns a message when the directory cannot be created or inspected, or
/// is a link.
fn prepare_config_dir(config: &std::path::Path) -> Result<(), String> {
    fs::create_dir_all(config).map_err(|err| err.to_string())?;
    if !crate::import::directory(&fs::symlink_metadata(config).map_err(|err| err.to_string())?) {
        return Err(
            "The Item Search settings folder must be a regular folder, without a link.".into(),
        );
    }
    Ok(())
}

/// Opens or creates the lock file `name` in the config directory without
/// locking it.
///
/// Links are never followed (`O_NOFOLLOW` on Unix,
/// `FILE_FLAG_OPEN_REPARSE_POINT` on Windows) and anything other than a
/// regular file is rejected. New files get mode `0600` on Unix.
///
/// Closing the file releases the OS lock. The lock file itself stays in
/// place so future launches always lock the same file.
///
/// # Errors
///
/// Returns a message when the config directory is unusable or the file
/// cannot be opened or is not a regular file.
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

/// Blocks until the exclusive OS lock on `name` is held and returns the file
/// that holds it; dropping the file releases the lock.
///
/// # Errors
///
/// Returns a message when the lock file cannot be opened or locked.
pub fn lock(name: &str) -> Result<fs::File, String> {
    let file = open_lock(name)?;
    file.lock().map_err(|err| err.to_string())?;
    Ok(file)
}

/// Takes the nonblocking single-instance lock shared by the GUI and the TUI.
///
/// Keep the returned file alive for the life of the process.
///
/// # Errors
///
/// Returns a user-facing message when another instance holds the lock or
/// the lock cannot be checked.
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

/// Returns the full path of the settings file.
fn settings_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(SETTINGS_FILE))
}

/// Returns the remembered folder only if it still exists as a directory.
pub fn load_folder() -> Option<PathBuf> {
    let settings = read();
    settings.folder.filter(|folder| folder.is_dir())
}

/// Remembers `folder` as the dumps folder.
///
/// # Errors
///
/// Returns a message when the settings lock or atomic write fails.
pub fn save_folder(folder: &std::path::Path) -> Result<(), String> {
    let _guard = lock("settings.lock")?;
    let mut settings = read();
    settings.folder = Some(folder.to_path_buf());
    write(&settings)
}

/// Atomically replaces the settings file with `settings` as CRLF JSON.
///
/// Callers hold `settings.lock` so concurrent read-modify-write cycles do
/// not lose updates.
///
/// # Errors
///
/// Returns a message when the config directory is unusable or the
/// temporary file cannot be written or persisted.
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

/// Returns the stored settings, or defaults when the file is missing or invalid.
fn read() -> Settings {
    settings_path()
        .and_then(|path| read_settings(&path))
        .unwrap_or_default()
}

/// Reads settings from `path` when its folder is a real directory, the file
/// is regular and not a link, and it is at most [`MAX_SETTINGS_BYTES`].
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

/// Returns the remembered manual source, if any.
pub fn load_source() -> Option<PathBuf> {
    read().source
}

/// Remembers `source` as the manual source; `None` returns to auto-detection.
///
/// # Errors
///
/// Returns a message when the settings lock or atomic write fails.
pub fn save_source(source: Option<PathBuf>) -> Result<(), String> {
    let _guard = lock("settings.lock")?;
    let mut settings = read();
    settings.source = source;
    write(&settings)
}

/// Returns whether detailed import validation logging is enabled.
pub fn verbose_import() -> bool {
    read().verbose_import
}

/// Turns detailed import validation logging on or off.
///
/// # Errors
///
/// Returns a message when the settings lock or atomic write fails.
pub fn set_verbose_import(enabled: bool) -> Result<(), String> {
    let _guard = lock("settings.lock")?;
    let mut settings = read();
    settings.verbose_import = enabled;
    write(&settings)
}

/// Unit tests for settings file safety checks.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// Guards rejection of linked files, linked folders, and oversized files.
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
