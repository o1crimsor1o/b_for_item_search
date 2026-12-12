//! IPC surface exposed to the webview. Every command here must also be listed
//! in `build.rs` and granted in `capabilities/main.json`.
//!
//! The webview never supplies a filesystem path: the folder is chosen through
//! the native dialog on the Rust side and held in [`AppState`].
//!
//! Loading stores one immutable [`Comparison`] under a fresh revision UUID.
//! View and export requests must name that revision, so a request built from
//! data the user no longer sees is rejected instead of answered with
//! different rows. File and import work runs on Tauri's blocking thread
//! pool. Native dialogs block inside their async command, and the small
//! synchronous commands (`current_folder`, `current_source`,
//! `inventory_categories`, `diagnostics`) run on the main thread.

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

/// Desktop state shared by every command.
pub struct AppState {
    /// Current folder and loaded comparison.
    inventory: Mutex<InventoryState>,
    /// Import awaiting Overwrite or Cancel. Its mutex also serializes refresh
    /// with snapshot removal, backup, and restore within this process.
    pending: Arc<Mutex<Option<PendingImport>>>,
}

/// The folder and the comparison loaded from it.
struct InventoryState {
    /// Dumps folder chosen by the user, if any.
    folder: Option<PathBuf>,
    /// Most recent successful load of `folder`; cleared when the folder changes.
    loaded: Option<LoadedInventory>,
}

/// A loaded comparison and its revision, sent to the webview with the
/// comparison's fields flattened alongside `revision`.
#[derive(Clone, serde::Serialize)]
pub struct LoadedInventory {
    /// Random UUID identifying this load.
    revision: String,
    /// The comparison, shared with in-flight view and export requests.
    #[serde(flatten)]
    data: Arc<Comparison>,
}

impl AppState {
    /// Creates the state with the remembered `folder` and nothing loaded.
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            inventory: Mutex::new(InventoryState {
                folder,
                loaded: None,
            }),
            pending: Default::default(),
        }
    }

    /// Locks the inventory state, recovering from a poisoned mutex because
    /// the state stays consistent even if a holder panicked.
    fn inventory(&self) -> std::sync::MutexGuard<'_, InventoryState> {
        self.inventory
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Returns a copy of the current folder.
    fn folder(&self) -> Option<PathBuf> {
        self.inventory().folder.clone()
    }

    /// Makes `folder` current and drops the loaded comparison.
    fn set_folder(&self, folder: PathBuf) {
        let mut state = self.inventory();
        state.folder = Some(folder);
        state.loaded = None;
    }

    /// Returns the loaded comparison if its revision is `revision`.
    ///
    /// # Errors
    ///
    /// Returns a "reload" message when nothing is loaded or the revision is
    /// stale.
    fn comparison(&self, revision: &str) -> Result<Arc<Comparison>, String> {
        self.inventory()
            .loaded
            .as_ref()
            .filter(|loaded| loaded.revision == revision)
            .map(|loaded| Arc::clone(&loaded.data))
            .ok_or_else(|| "The inventory changed. Reload the folder and try again.".into())
    }
}

/// Returns the current folder for display.
#[tauri::command]
pub fn current_folder(state: State<'_, AppState>) -> Option<String> {
    state.folder().map(|folder| folder.display().to_string())
}

/// Opens the native folder picker and makes the chosen folder current.
///
/// Returns the newly selected folder, or `None` if the dialog was cancelled.
/// Choosing a folder invalidates the loaded revision. Failing to remember the
/// folder in settings is reported on stderr but does not fail the command.
///
/// # Errors
///
/// Returns a message when the picked path is unsupported or not a folder.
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

/// Loads the current folder into a new revision and returns it.
///
/// The result is discarded if the folder changed while loading.
///
/// # Errors
///
/// Returns a message when no folder is selected, the folder cannot be read,
/// or it changed during the load.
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

/// Returns the shared category catalog as `(key, label)` pairs.
#[tauri::command]
pub fn inventory_categories() -> &'static [(&'static str, &'static str)] {
    CATEGORIES
}

/// The projected Inventory table for one query.
#[derive(serde::Serialize)]
pub struct InventoryView {
    /// Column order: the characters the query covers.
    characters: Vec<String>,
    /// Non-empty categories in display order.
    groups: Vec<ViewGroup>,
}

/// One category of the projected table.
#[derive(serde::Serialize)]
struct ViewGroup {
    /// Index into [`CATEGORIES`].
    category: usize,
    /// Filtered quantity across the group's rows.
    quantity: u64,
    /// Item rows in display order.
    rows: Vec<ViewRow>,
}

/// One item of the projected table.
#[derive(serde::Serialize)]
struct ViewRow {
    /// Index into the loaded comparison's items.
    index: usize,
    /// Filtered total for the row.
    total: u64,
    /// Filtered quantity per character, in [`InventoryView::characters`] order.
    counts: Vec<u64>,
}

/// Applies `query` to the loaded comparison and returns the table.
///
/// # Errors
///
/// Returns a message when `revision` is stale or the worker fails.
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

/// Outcome of [`refresh_inventory`], tagged by `status` (`ready` or
/// `confirm`).
#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RefreshResult {
    /// The refresh finished or was cancelled.
    Ready {
        /// Message to show, if any.
        notice: Option<String>,
        /// Source that was used, when one was found.
        source: Option<String>,
    },
    /// The import replaces a saved snapshot and awaits Overwrite or Cancel.
    Confirm {
        /// Confirmation token to send back with the user's choice.
        id: String,
        /// Description of the replacement.
        message: String,
        /// Source being imported.
        source: String,
    },
}

/// An import held until the user answers its confirmation.
struct PendingImport {
    /// Token that the confirmation must echo.
    id: String,
    /// Folder the import targets; a different current folder expires it.
    folder: PathBuf,
    /// The prepared dump, imported as read.
    dump: Box<crate::import::Prepared>,
    /// Source path, reported back on completion.
    source: PathBuf,
    /// Destination revision the confirmation applies to.
    revision: String,
}

/// Returns the manual source for display, or `None` in Auto-detect mode.
#[tauri::command]
pub fn current_source() -> Option<String> {
    settings::load_source().map(|path| path.display().to_string())
}

/// Chooses a manual source with the native file picker, or with `clear`
/// returns to Auto-detect. Returns the new manual source, or `None`.
///
/// # Errors
///
/// Returns a message when the path is unsupported or settings cannot be saved.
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

/// Runs Refresh, or answers a pending confirmation.
///
/// Without `confirmation`, discards any pending import, selects a source,
/// and imports it, possibly returning [`RefreshResult::Confirm`]. With
/// `confirmation`, the matching pending import is either cancelled (`cancel`)
/// or applied against its recorded destination revision.
///
/// # Errors
///
/// Returns a message when no folder is selected, the confirmation expired,
/// source selection fails, or the import fails.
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

/// Opens a catalogued Fallout Wiki article in the default browser.
///
/// # Errors
///
/// Returns a message when the page is not catalogued or the browser fails.
#[tauri::command]
pub async fn open_wiki_page(page: u32) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::wiki::open(page))
        .await
        .map_err(|error| error.to_string())?
}

/// Returns the stored thumbnail for an item as a `data:` URL, or `None`.
///
/// # Errors
///
/// Returns a message when the name is invalid or the thumbnail is unreadable.
#[tauri::command]
pub async fn item_image(item_type: ItemType, name: String) -> Result<Option<String>, String> {
    let path = crate::item_images::path(item_type, &name)?;
    tauri::async_runtime::spawn_blocking(move || crate::item_images::load(&path))
        .await
        .map_err(|err| err.to_string())?
}

/// Outcome of [`change_item_image`], tagged by `status`.
#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ImageChange {
    /// The user closed the picker.
    Cancelled,
    /// A new thumbnail was stored.
    Saved {
        /// The thumbnail as a `data:` URL.
        image: String,
    },
    /// The thumbnail was deleted.
    Removed,
}

/// Replaces an item's thumbnail with an image chosen in the native picker,
/// or with `remove` deletes it.
///
/// # Errors
///
/// Returns a message when the name, image, or image folder is invalid or
/// the file operation fails.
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

/// Where an export was written.
#[derive(serde::Serialize)]
pub struct SavedExport {
    /// Destination chosen by the user.
    path: String,
    /// Number of exported item rows.
    rows: usize,
}

/// Exports the rows matching `query`, optionally narrowed to the item
/// indices in `selection`, to a destination chosen in the native save dialog.
///
/// The content is built before the dialog opens, so an empty result fails
/// without prompting. The file is written atomically. Returns `None` when
/// the dialog is cancelled.
///
/// # Errors
///
/// Returns a message when `revision` is stale, nothing matches, encoding
/// fails, or the file cannot be written.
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

/// Removes an imported snapshot after re-verifying its identity; see
/// [`workflow::remove`]. Clears any pending import on success.
///
/// # Errors
///
/// Returns a message when no folder is selected or removal is refused or
/// fails.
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

/// Backs up the current folder's snapshots to a file chosen in the native
/// save dialog and returns how many were saved, or `None` when cancelled.
///
/// # Errors
///
/// Returns a message when no folder is selected or the backup fails.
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

/// Restores a backup chosen in the native picker into a new folder under a
/// chosen parent, then makes that folder current and remembers it.
///
/// Returns the restored folder, or `None` when either dialog is cancelled.
/// Failing to remember the folder is logged but does not fail the command.
///
/// # Errors
///
/// Returns a message when a path is unsupported or the restore fails.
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

/// Diagnostics shown in the About dialog.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSettings {
    /// Whether verbose import logging is enabled.
    verbose_import: bool,
    /// Contents of both log segments.
    log: String,
    /// Build report; see [`crate::diagnostics::build_info`].
    build_info: String,
}

/// Returns diagnostics, first setting verbose import logging when `verbose`
/// is given.
///
/// # Errors
///
/// Returns a message when the preference cannot be saved.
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

/// Returns the system report, which includes the install path; requested
/// only by an explicit user action.
///
/// # Errors
///
/// Returns a message when the worker fails.
#[tauri::command]
pub async fn system_info() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(crate::diagnostics::system_info)
        .await
        .map_err(|err| err.to_string())
}

/// Reports what Auto-detect would import without writing a snapshot; see
/// [`workflow::preview`].
///
/// # Errors
///
/// Returns a message when every candidate is invalid or the folder cannot
/// be read.
#[tauri::command]
pub async fn preview_source(
    state: State<'_, AppState>,
) -> Result<Option<workflow::SourcePreview>, String> {
    let folder = state.folder();
    tauri::async_runtime::spawn_blocking(move || workflow::preview(folder.as_deref()))
        .await
        .map_err(|err| err.to_string())?
}

/// Unit tests for desktop revision handling.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards revision serialization and invalidation on a folder change.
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
