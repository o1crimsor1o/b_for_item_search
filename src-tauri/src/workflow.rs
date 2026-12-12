//! Shared client workflows: loading a folder, choosing and previewing a
//! refresh source, importing, and managing snapshots.
//!
//! Both the GUI commands and the TUI call these functions, which add the
//! cross-process `snapshots.lock` and the diagnostic events around the
//! lower-level modules.

use std::path::{Path, PathBuf};

use crate::diagnostics::{record, validation_detail};
use crate::import::{self, Import, Prepared};
use crate::inventory::{self, model::Comparison, Limits};
use crate::settings;

/// Loads the comparison for `folder` and records the outcome.
///
/// # Errors
///
/// Returns a message naming the folder when it cannot be listed.
pub fn load(folder: &Path) -> Result<Comparison, String> {
    let result = inventory::load_folder(folder, &Limits::default());
    record_storage(&result, "folder_loaded");
    if result.as_ref().is_ok_and(|data| !data.warnings.is_empty()) {
        record("storage", "dump_files_skipped", None);
    }
    result.map_err(|err| format!("Could not read {}: {err}", folder.display()))
}

/// Outcome of choosing a refresh source.
pub enum Source {
    /// No manual source is set and Steam discovery found no candidate.
    Missing,
    /// The source matches a snapshot already imported from it; holds its path.
    Unchanged(PathBuf),
    /// The source was read and validated.
    Prepared {
        /// Path of the source.
        path: PathBuf,
        /// The validated dump.
        dump: Box<Prepared>,
    },
}

/// Picks the refresh source and prepares it.
///
/// Uses the saved manual source, or else tries each Steam candidate in
/// priority order until one validates. With `preview` set, the manual source
/// is ignored and the unchanged check is skipped, so Auto-detect can report
/// what Steam discovery would find. `folder` supplies the saved snapshots for
/// the unchanged check.
///
/// # Errors
///
/// Returns the last candidate's validation message, suggesting a manual
/// source when discovery was automatic, or a message when `folder` cannot be
/// listed.
pub fn select_source(folder: Option<&Path>, preview: bool) -> Result<Source, String> {
    let manual = if preview {
        None
    } else {
        settings::load_source()
    };
    let is_manual = manual.is_some();
    let paths = manual.map_or_else(crate::steam::candidates, |path| vec![path]);
    let event = if is_manual {
        "manual_source"
    } else if paths.is_empty() {
        "steam_dump_missing"
    } else {
        "steam_dump_found"
    };
    record("detection", event, None);
    if paths.is_empty() {
        return Ok(Source::Missing);
    }
    let (records, _) = folder
        .map(|folder| inventory::read_dumps(folder, &Limits::default()))
        .transpose()
        .map_err(|err| err.to_string())?
        .unwrap_or_default();
    let verbose = settings::verbose_import();
    let mut error = String::new();
    for path in paths {
        if !preview && import::source_is_unchanged(&records, &path) {
            record("import", "unchanged", None);
            return Ok(Source::Unchanged(path));
        }
        match import::prepare(&path) {
            Ok(dump) => {
                return Ok(Source::Prepared {
                    path,
                    dump: Box::new(dump),
                })
            }
            Err(err) => {
                record(
                    "validation",
                    "source_rejected",
                    verbose.then(|| validation_detail(&err)),
                );
                error = format!("Could not read {}: {err}", path.display());
            }
        }
    }
    if !is_manual {
        error.push_str(". Try selecting a source file.");
    }
    Err(error)
}

/// What Auto-detect found, for display.
#[derive(serde::Serialize)]
pub struct SourcePreview {
    /// Path of the source that validated.
    pub path: String,
    /// Character name in the source.
    pub character: String,
    /// Character level in the source.
    pub level: u64,
    /// Comparison with the saved copy; see [`import::preview_status`].
    pub status: &'static str,
}

/// Runs Steam discovery without importing (only a diagnostic event is
/// logged) and compares the first valid
/// source with the saved snapshots in `folder`.
///
/// Returns `None` when no Steam candidate exists.
///
/// # Errors
///
/// Returns a message when every candidate fails validation or `folder`
/// cannot be listed.
pub fn preview(folder: Option<&Path>) -> Result<Option<SourcePreview>, String> {
    let Source::Prepared { path, dump } = select_source(None, true)? else {
        return Ok(None);
    };
    let (records, _) = folder
        .map(|folder| inventory::read_dumps(folder, &Limits::default()))
        .transpose()
        .map_err(|err| err.to_string())?
        .unwrap_or_default();
    let status = import::preview_status(&dump, folder, &records);
    Ok(Some(SourcePreview {
        path: path.display().to_string(),
        character: dump.name,
        level: dump.level,
        status,
    }))
}

/// Imports `dump` into `folder` under `snapshots.lock`; see [`import::apply`].
///
/// # Errors
///
/// Returns a message when the lock cannot be taken or the import fails.
pub fn apply(folder: &Path, dump: &Prepared, revision: Option<&str>) -> Result<Import, String> {
    let _guard = settings::lock("snapshots.lock")?;
    let outcome = import::apply(folder, dump, revision);
    let event = match &outcome {
        Ok(Import::Saved(_)) => "saved",
        Ok(Import::Unchanged) => "unchanged",
        Ok(Import::Confirm { .. }) => "confirmation_required",
        Err(_) => "save_failed",
    };
    record("import", event, None);
    outcome
}

/// Removes snapshot `id` under `snapshots.lock`, protecting every Steam
/// candidate and the manual source; see [`crate::snapshots::remove`].
///
/// # Errors
///
/// Returns a message when the lock cannot be taken or removal is refused or
/// fails.
pub fn remove(folder: &Path, id: &str, updated_unix_ms: Option<u64>) -> Result<(), String> {
    let _guard = settings::lock("snapshots.lock")?;
    let mut sources = crate::steam::candidates();
    sources.extend(settings::load_source());
    let result = crate::snapshots::remove(folder, id, updated_unix_ms, &sources);
    record_storage(&result, "snapshot_removed");
    result
}

/// Backs up `folder`'s snapshots to `path` under `snapshots.lock` and
/// returns how many were saved; see [`crate::snapshots::backup`].
///
/// # Errors
///
/// Returns a message when the lock cannot be taken or the backup fails.
pub fn backup(folder: &Path, path: &Path) -> Result<usize, String> {
    let _guard = settings::lock("snapshots.lock")?;
    let result = crate::snapshots::backup(folder, path);
    record_storage(&result, "backup_saved");
    result
}

/// Restores `backup` into a new folder under `parent` and returns its path;
/// see [`crate::snapshots::restore`].
///
/// Takes no lock: restore only writes a fresh folder.
///
/// # Errors
///
/// Returns a message when the restore fails.
pub fn restore(backup: &Path, parent: &Path) -> Result<PathBuf, String> {
    let result = crate::snapshots::restore(backup, parent);
    record_storage(&result, "backup_restored");
    result
}

/// Records `event` on success, or `operation_failed` with `event` as detail.
fn record_storage<T, E>(result: &Result<T, E>, event: &'static str) {
    if result.is_ok() {
        record("storage", event, None);
    } else {
        record("storage", "operation_failed", Some(event));
    }
}
