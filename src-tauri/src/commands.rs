//! IPC surface exposed to the webview. Every command here must also be listed
//! in `build.rs` and granted in `capabilities/main.json`.
//!
//! The webview never supplies a filesystem path: the folder is chosen through
//! the native dialog on the Rust side and held in [`AppState`].

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::inventory::{self, model::Comparison, Limits};
use crate::settings;

pub struct AppState {
    folder: Mutex<Option<PathBuf>>,
    pending: std::sync::Arc<Mutex<Option<PendingImport>>>,
    config: Mutex<Option<crate::config::Editor>>,
}

impl AppState {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder: Mutex::new(folder),
            pending: Default::default(),
            config: Default::default(),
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
    if let Err(err) = settings::save_folder(&app, &folder) {
        eprintln!("could not remember folder: {err}");
    }
    Ok(Some(folder.display().to_string()))
}

#[tauri::command]
pub async fn load_inventory(state: State<'_, AppState>) -> Result<Comparison, String> {
    let folder = state.folder().ok_or("No folder selected")?;
    tauri::async_runtime::spawn_blocking(move || {
        inventory::load_folder(&folder, &Limits::default())
            .map_err(|err| format!("Could not read {}: {err}", folder.display()))
    })
    .await
    .map_err(|err| format!("Loading failed: {err}"))?
}

#[derive(serde::Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum RefreshResult {
    Ready { notice: Option<String> },
    Confirm { id: String, message: String },
}

struct PendingImport {
    id: String,
    folder: PathBuf,
    dump: crate::import::Prepared,
    revision: String,
}

#[tauri::command]
pub async fn pick_source(app: AppHandle, clear: bool) -> Result<Option<String>, String> {
    if clear {
        settings::save_source(&app, None)?;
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
    settings::save_source(&app, Some(source.clone()))?;
    Ok(Some(source.display().to_string()))
}

#[tauri::command]
pub async fn refresh_inventory(
    app: AppHandle,
    state: State<'_, AppState>,
    confirmation: Option<String>,
    cancel: bool,
) -> Result<RefreshResult, String> {
    use crate::import::{self, Import};

    let folder = state.folder().ok_or("No folder selected")?;
    let pending = state.pending.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut pending = pending.lock().map_err(|err| err.to_string())?;
        let (dump, revision) = if let Some(id) = confirmation {
            let request = pending
                .take()
                .filter(|request| request.id == id && request.folder == folder)
                .ok_or("Import confirmation expired. Refresh again")?;
            if cancel {
                return Ok(RefreshResult::Ready { notice: None });
            }
            (request.dump, Some(request.revision))
        } else {
            *pending = None;
            let (paths, manual) = match settings::load_source(&app) {
                Some(path) => (vec![path], true),
                None => (crate::steam::candidates(), false),
            };
            if paths.is_empty() {
                return Ok(RefreshResult::Ready {
                    notice: Some(
                        "No Invent-O-Matic dump found. Use Pick file to select one.".into(),
                    ),
                });
            }
            let (records, _) = inventory::read_dumps(&folder, &Limits::default())
                .map_err(|err| err.to_string())?;
            let mut error = String::new();
            let mut prepared = None;
            for path in paths {
                if import::source_is_unchanged(&records, &path) {
                    return Ok(RefreshResult::Ready {
                        notice: Some("Dump is unchanged.".into()),
                    });
                }
                match import::prepare(&path) {
                    Ok(dump) => {
                        prepared = Some(dump);
                        break;
                    }
                    Err(err) => error = format!("Could not import {}: {err}", path.display()),
                }
            }
            let dump = prepared.ok_or_else(|| {
                if manual {
                    error.clone()
                } else {
                    format!("{error}. Try Pick file.")
                }
            })?;
            (dump, None)
        };
        match import::apply(&folder, &dump, revision.as_deref())? {
            Import::Unchanged => Ok(RefreshResult::Ready {
                notice: Some("Dump is unchanged.".into()),
            }),
            Import::Saved(notice) => Ok(RefreshResult::Ready {
                notice: Some(notice),
            }),
            Import::Confirm { revision, message } => {
                let id = uuid::Uuid::new_v4().to_string();
                *pending = Some(PendingImport {
                    id: id.clone(),
                    folder,
                    dump,
                    revision,
                });
                Ok(RefreshResult::Confirm { id, message })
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
pub async fn open_mod_config(
    app: AppHandle,
    state: State<'_, AppState>,
    manual: bool,
    game_mod: crate::config::Mod,
) -> Result<Option<crate::config::View>, String> {
    let path = if manual {
        let Some(picked) = app
            .dialog()
            .file()
            .add_filter("Mod configuration", &["json"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        picked.into_path().map_err(|error| error.to_string())?
    } else {
        crate::steam::mod_config(game_mod.filename()).ok_or_else(|| {
            format!(
                "{} was not found in Steam. Use Pick config file.",
                game_mod.filename()
            )
        })?
    };
    let editor = crate::config::Editor::load(&path, game_mod)?;
    let view = editor.view();
    *state.config.lock().map_err(|error| error.to_string())? = Some(editor);
    Ok(Some(view))
}

#[tauri::command]
pub async fn preview_mod_config(
    state: State<'_, AppState>,
    changes: std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<crate::config::Preview, String> {
    state
        .config
        .lock()
        .map_err(|error| error.to_string())?
        .as_mut()
        .ok_or("Open a mod configuration first")?
        .preview(changes)
}

#[tauri::command]
pub async fn apply_mod_config(
    state: State<'_, AppState>,
    id: String,
) -> Result<crate::config::View, String> {
    state
        .config
        .lock()
        .map_err(|error| error.to_string())?
        .as_mut()
        .ok_or("Open a mod configuration first")?
        .apply(&id)
}
