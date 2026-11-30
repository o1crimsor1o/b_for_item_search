//! IPC surface exposed to the webview. Every command here must also be listed
//! in `build.rs` and granted in `capabilities/main.json`.
//!
//! The webview never supplies a filesystem path: the folder is chosen through
//! the native dialog on the Rust side and held in [`AppState`].

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::inventory::{model::Comparison, types::ItemType};
use crate::{settings, workflow};

pub struct AppState {
    folder: Mutex<Option<PathBuf>>,
    pending: std::sync::Arc<Mutex<Option<PendingImport>>>,
}

impl AppState {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder: Mutex::new(folder),
            pending: Default::default(),
        }
    }

    fn folder(&self) -> Option<PathBuf> {
        self.folder
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn set_folder(&self, folder: PathBuf) {
        *self
            .folder
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(folder);
    }
}

#[tauri::command]
pub fn current_folder(state: State<'_, AppState>) -> Option<String> {
    state.folder().map(|folder| folder.display().to_string())
}

/// Returns the newly selected folder, or `None` if the dialog was cancelled.
#[tauri::command]
pub async fn pick_folder(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let Some(picked) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let folder = picked
        .into_path()
        .map_err(|err| format!("Unsupported folder: {err}"))?;
    if !folder.is_dir() {
        return Err("The selected path is not a folder".into());
    }

    state.set_folder(folder.clone());
    if let Err(err) = settings::save_folder(&folder) {
        eprintln!("could not remember folder: {err}");
    }
    Ok(Some(folder.display().to_string()))
}

#[tauri::command]
pub async fn load_inventory(state: State<'_, AppState>) -> Result<Comparison, String> {
    let folder = state.folder().ok_or("No folder selected")?;
    tauri::async_runtime::spawn_blocking(move || workflow::load(&folder))
        .await
        .map_err(|err| format!("Loading failed: {err}"))?
}

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RefreshResult {
    Ready {
        notice: Option<String>,
        source: Option<String>,
    },
    Confirm {
        id: String,
        message: String,
        source: String,
    },
}

struct PendingImport {
    id: String,
    folder: PathBuf,
    dump: Box<crate::import::Prepared>,
    source: PathBuf,
    revision: String,
}

#[tauri::command]
pub fn current_source() -> Option<String> {
    settings::load_source().map(|path| path.display().to_string())
}

#[tauri::command]
pub async fn pick_source(app: AppHandle, clear: bool) -> Result<Option<String>, String> {
    if clear {
        settings::save_source(None)?;
        return Ok(None);
    }
    let Some(source) = app
        .dialog()
        .file()
        .add_filter("Inventory dump", &["ini", "json"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let source = source.into_path().map_err(|err| err.to_string())?;
    settings::save_source(Some(source.clone()))?;
    Ok(Some(source.display().to_string()))
}

#[tauri::command]
pub async fn refresh_inventory(
    state: State<'_, AppState>,
    confirmation: Option<String>,
    cancel: bool,
) -> Result<RefreshResult, String> {
    use crate::import::Import;
    use crate::workflow::Source;

    let folder = state.folder().ok_or("No folder selected")?;
    let pending = state.pending.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut pending = pending.lock().map_err(|err| err.to_string())?;
        let (dump, source, revision) =
            if let Some(id) = confirmation {
                let request = pending
                    .take()
                    .filter(|request| request.id == id && request.folder == folder)
                    .ok_or("Import confirmation expired. Refresh again")?;
                if cancel {
                    crate::diagnostics::record("import", "overwrite_cancelled", None);
                    return Ok(RefreshResult::Ready {
                        notice: None,
                        source: Some(request.source.display().to_string()),
                    });
                }
                (request.dump, request.source, Some(request.revision))
            } else {
                *pending = None;
                match workflow::select_source(Some(&folder), false)? {
                    Source::Missing => return Ok(RefreshResult::Ready {
                        notice: Some(
                            "No Invent-O-Matic dump found. Use Choose source file to select one."
                                .into(),
                        ),
                        source: None,
                    }),
                    Source::Unchanged(path) => {
                        return Ok(RefreshResult::Ready {
                            notice: Some("Dump is unchanged.".into()),
                            source: Some(path.display().to_string()),
                        })
                    }
                    Source::Prepared { dump, path } => (dump, path, None),
                }
            };
        match workflow::apply(&folder, &dump, revision.as_deref())? {
            Import::Unchanged => Ok(RefreshResult::Ready {
                notice: Some("Dump is unchanged.".into()),
                source: Some(source.display().to_string()),
            }),
            Import::Saved(notice) => Ok(RefreshResult::Ready {
                notice: Some(notice),
                source: Some(source.display().to_string()),
            }),
            Import::Confirm { revision, message } => {
                let id = uuid::Uuid::new_v4().to_string();
                let source_label = source.display().to_string();
                *pending = Some(PendingImport {
                    id: id.clone(),
                    folder,
                    dump,
                    source,
                    revision,
                });
                Ok(RefreshResult::Confirm {
                    id,
                    message,
                    source: source_label,
                })
            }
        }
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn open_wiki_page(page: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::wiki::open(page))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn item_image(item_type: ItemType, name: String) -> Result<Option<String>, String> {
    let path = crate::item_images::path(item_type, &name)?;
    tauri::async_runtime::spawn_blocking(move || crate::item_images::load(&path))
        .await
        .map_err(|err| err.to_string())?
}

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ImageChange {
    Cancelled,
    Saved { image: String },
    Removed,
}

#[tauri::command]
pub async fn change_item_image(
    app: AppHandle,
    item_type: ItemType,
    name: String,
    remove: bool,
) -> Result<ImageChange, String> {
    let path = crate::item_images::path(item_type, &name)?;
    if remove {
        return tauri::async_runtime::spawn_blocking(move || {
            crate::item_images::remove(&path)?;
            Ok(ImageChange::Removed)
        })
        .await
        .map_err(|err| err.to_string())?;
    }
    let Some(source) = app
        .dialog()
        .file()
        .set_title("Choose a Fallout item image")
        .add_filter("PNG or JPEG", &["png", "jpg", "jpeg"])
        .blocking_pick_file()
    else {
        return Ok(ImageChange::Cancelled);
    };
    let source = source.into_path().map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let image = crate::item_images::save(&source, &path)?;
        Ok(ImageChange::Saved { image })
    })
    .await
    .map_err(|err| err.to_string())?
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Csv,
    Json,
    Txt,
}

#[tauri::command]
pub async fn save_export(
    app: AppHandle,
    format: ExportFormat,
    content: String,
) -> Result<Option<String>, String> {
    use std::io::Write;

    let (label, extension) = match format {
        ExportFormat::Csv => ("CSV spreadsheet", "csv"),
        ExportFormat::Json => ("JSON", "json"),
        ExportFormat::Txt => ("Plain text", "txt"),
    };
    let Some(destination) = app
        .dialog()
        .file()
        .set_title("Save inventory export")
        .set_file_name(format!("inventory.{extension}"))
        .add_filter(label, &[extension])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let destination = destination.into_path().map_err(|err| err.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let parent = destination.parent().ok_or("Invalid export path")?;
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|err| err.to_string())?;
        file.write_all(content.as_bytes())
            .map_err(|err| err.to_string())?;
        file.persist(&destination).map_err(|err| err.to_string())?;
        Ok(Some(destination.display().to_string()))
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn remove_snapshot(
    state: State<'_, AppState>,
    record_id: String,
    updated_unix_ms: Option<u64>,
) -> Result<(), String> {
    let folder = state.folder().ok_or("No folder selected")?;
    let pending = state.pending.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut pending = pending.lock().map_err(|err| err.to_string())?;
        let result = workflow::remove(&folder, &record_id, updated_unix_ms);
        if result.is_ok() {
            *pending = None;
        }
        result
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn backup_snapshots(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<usize>, String> {
    let folder = state.folder().ok_or("No folder selected")?;
    let Some(path) = app
        .dialog()
        .file()
        .set_title("Back up imported snapshots")
        .set_file_name("inventory.bfisbackup")
        .add_filter("Item Search backup", &["bfisbackup"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|err| err.to_string())?;
    let pending = state.pending.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = pending.lock().map_err(|err| err.to_string())?;
        workflow::backup(&folder, &path).map(Some)
    })
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub async fn restore_snapshots(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<String>, String> {
    let Some(backup) = app
        .dialog()
        .file()
        .set_title("Open a snapshot backup")
        .add_filter("Item Search backup", &["bfisbackup"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let backup = backup.into_path().map_err(|err| err.to_string())?;
    let Some(parent) = app
        .dialog()
        .file()
        .set_title("Choose where to create the restored snapshots folder")
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let parent = parent.into_path().map_err(|err| err.to_string())?;
    let pending = state.pending.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        let mut pending = pending.lock().map_err(|err| err.to_string())?;
        let result = workflow::restore(&backup, &parent);
        if result.is_ok() {
            *pending = None;
        }
        result
    })
    .await
    .map_err(|err| err.to_string())??;
    if settings::save_folder(&path).is_err() {
        crate::diagnostics::record("storage", "settings_write_failed", None);
    }
    state.set_folder(path.clone());
    Ok(Some(path.display().to_string()))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSettings {
    verbose_import: bool,
    log: String,
    build_info: String,
}

#[tauri::command]
pub fn diagnostics(verbose: Option<bool>) -> Result<DiagnosticSettings, String> {
    if let Some(enabled) = verbose {
        settings::set_verbose_import(enabled)?;
    }
    Ok(DiagnosticSettings {
        verbose_import: settings::verbose_import(),
        log: crate::diagnostics::read_log(),
        build_info: crate::diagnostics::build_info(),
    })
}

#[tauri::command]
pub async fn system_info() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(crate::diagnostics::system_info)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn preview_source(
    state: State<'_, AppState>,
) -> Result<Option<workflow::SourcePreview>, String> {
    let folder = state.folder();
    tauri::async_runtime::spawn_blocking(move || workflow::preview(folder.as_deref()))
        .await
        .map_err(|err| err.to_string())?
}
