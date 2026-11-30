//! IPC surface exposed to the webview. Every command here must also be listed
//! in `build.rs` and granted in `capabilities/main.json`.
//!
//! The webview never supplies a filesystem path: the folder is chosen through
//! the native dialog on the Rust side and held in [`AppState`].

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::inventory::{
    export::ExportFormat,
    model::Comparison,
    types::ItemType,
    view::{Query, CATEGORIES},
};
use crate::{settings, workflow};

pub struct AppState {
    inventory: Mutex<InventoryState>,
    pending: Arc<Mutex<Option<PendingImport>>>,
}

struct InventoryState {
    folder: Option<PathBuf>,
    loaded: Option<LoadedInventory>,
}

#[derive(Clone, serde::Serialize)]
pub struct LoadedInventory {
    revision: String,
    #[serde(flatten)]
    data: Arc<Comparison>,
}

impl AppState {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            inventory: Mutex::new(InventoryState {
                folder,
                loaded: None,
            }),
            pending: Default::default(),
        }
    }

    fn inventory(&self) -> std::sync::MutexGuard<'_, InventoryState> {
        self.inventory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn folder(&self) -> Option<PathBuf> {
        self.inventory().folder.clone()
    }

    fn set_folder(&self, folder: PathBuf) {
        let mut state = self.inventory();
        state.folder = Some(folder);
        state.loaded = None;
    }

    fn comparison(&self, revision: &str) -> Result<Arc<Comparison>, String> {
        self.inventory()
            .loaded
            .as_ref()
            .filter(|loaded| loaded.revision == revision)
            .map(|loaded| Arc::clone(&loaded.data))
            .ok_or_else(|| "The inventory changed. Reload the folder and try again.".into())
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
pub async fn load_inventory(state: State<'_, AppState>) -> Result<LoadedInventory, String> {
    let folder = state.folder().ok_or("No folder selected")?;
    let path = folder.clone();
    let data = tauri::async_runtime::spawn_blocking(move || workflow::load(&path))
        .await
        .map_err(|err| format!("Loading failed: {err}"))??;
    let loaded = LoadedInventory {
        revision: uuid::Uuid::new_v4().to_string(),
        data: Arc::new(data),
    };
    let mut state = state.inventory();
    if state.folder.as_ref() != Some(&folder) {
        return Err("The inventory folder changed. Load the new folder again.".into());
    }
    state.loaded = Some(loaded.clone());
    Ok(loaded)
}

#[tauri::command]
pub fn inventory_categories() -> &'static [(&'static str, &'static str)] {
    CATEGORIES
}

#[derive(serde::Serialize)]
pub struct InventoryView {
    characters: Vec<String>,
    groups: Vec<ViewGroup>,
}

#[derive(serde::Serialize)]
struct ViewGroup {
    category: usize,
    quantity: u64,
    rows: Vec<ViewRow>,
}

#[derive(serde::Serialize)]
struct ViewRow {
    index: usize,
    total: u64,
    counts: Vec<u64>,
}

#[tauri::command]
pub async fn view_inventory(
    state: State<'_, AppState>,
    revision: String,
    query: Query,
) -> Result<InventoryView, String> {
    let data = state.comparison(&revision)?;
    tauri::async_runtime::spawn_blocking(move || {
        let names = query.names(&data);
        let groups = query
            .groups(&data)
            .into_iter()
            .map(|group| ViewGroup {
                category: group.category,
                quantity: group.quantity,
                rows: group
                    .items
                    .into_iter()
                    .map(|index| {
                        let item = &data.items[index];
                        ViewRow {
                            index,
                            total: query.total(item),
                            counts: names.iter().map(|name| query.holding(item, name)).collect(),
                        }
                    })
                    .collect(),
            })
            .collect();
        InventoryView {
            characters: names.into_iter().map(str::to_owned).collect(),
            groups,
        }
    })
    .await
    .map_err(|err| err.to_string())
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

#[derive(serde::Serialize)]
pub struct SavedExport {
    path: String,
    rows: usize,
}

#[tauri::command]
pub async fn save_export(
    app: AppHandle,
    state: State<'_, AppState>,
    revision: String,
    query: Query,
    selection: Option<BTreeSet<usize>>,
    format: ExportFormat,
) -> Result<Option<SavedExport>, String> {
    use std::io::Write;

    let data = state.comparison(&revision)?;
    let (content, rows) = tauri::async_runtime::spawn_blocking(move || {
        let matches = query
            .groups(&data)
            .into_iter()
            .flat_map(|group| {
                group
                    .items
                    .into_iter()
                    .map(move |index| (group.category, index))
            })
            .filter(|(_, index)| {
                selection
                    .as_ref()
                    .is_none_or(|selected| selected.contains(index))
            })
            .collect::<Vec<_>>();
        if matches.is_empty() {
            return Err(
                "No matching rows to export. Change the filters or export scope.".to_owned(),
            );
        }
        query
            .export(&data, &matches, format)
            .map(|content| (content, matches.len()))
    })
    .await
    .map_err(|err| err.to_string())??;

    let label = match format {
        ExportFormat::Csv => "CSV spreadsheet",
        ExportFormat::Json => "JSON",
        ExportFormat::Txt => "Plain text",
    };
    let extension = format.extension();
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
        Ok(Some(SavedExport {
            path: destination.display().to_string(),
            rows,
        }))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_revision_serializes_and_is_invalidated_when_the_folder_changes() {
        let state = AppState::new(Some(PathBuf::from("first")));
        let loaded = LoadedInventory {
            revision: "first-load".into(),
            data: Arc::new(Comparison {
                characters: Vec::new(),
                items: Vec::new(),
                warnings: Vec::new(),
            }),
        };
        let payload = serde_json::to_value(&loaded).unwrap();
        assert_eq!(payload["revision"], "first-load");
        assert!(payload["items"].is_array());
        state.inventory().loaded = Some(loaded);
        assert!(state.comparison("first-load").is_ok());
        assert!(state.comparison("stale").is_err());
        state.set_folder(PathBuf::from("second"));
        assert!(state.comparison("first-load").is_err());
    }
}
