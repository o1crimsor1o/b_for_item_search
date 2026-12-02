use std::path::{Path, PathBuf};

use crate::diagnostics::{record, validation_detail};
use crate::import::{self, Import, Prepared};
use crate::inventory::{self, model::Comparison, Limits};
use crate::settings;

pub fn load(folder: &Path) -> Result<Comparison, String> {
    let result = inventory::load_folder(folder, &Limits::default());
    record_storage(&result, "folder_loaded");
    if result.as_ref().is_ok_and(|data| !data.warnings.is_empty()) {
        record("storage", "dump_files_skipped", None);
    }
    result.map_err(|err| format!("Could not read {}: {err}", folder.display()))
}

pub enum Source {
    Missing,
    Unchanged(PathBuf),
    Prepared { path: PathBuf, dump: Box<Prepared> },
}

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

#[derive(serde::Serialize)]
pub struct SourcePreview {
    pub path: String,
    pub character: String,
    pub level: u64,
    pub status: &'static str,
}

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

pub fn remove(folder: &Path, id: &str, updated_unix_ms: Option<u64>) -> Result<(), String> {
    let _guard = settings::lock("snapshots.lock")?;
    let mut sources = crate::steam::candidates();
    sources.extend(settings::load_source());
    let result = crate::snapshots::remove(folder, id, updated_unix_ms, &sources);
    record_storage(&result, "snapshot_removed");
    result
}

pub fn backup(folder: &Path, path: &Path) -> Result<usize, String> {
    let _guard = settings::lock("snapshots.lock")?;
    let result = crate::snapshots::backup(folder, path);
    record_storage(&result, "backup_saved");
    result
}

pub fn restore(backup: &Path, parent: &Path) -> Result<PathBuf, String> {
    let result = crate::snapshots::restore(backup, parent);
    record_storage(&result, "backup_restored");
    result
}

fn record_storage<T, E>(result: &Result<T, E>, event: &'static str) {
    if result.is_ok() {
        record("storage", event, None);
    } else {
        record("storage", "operation_failed", Some(event));
    }
}
