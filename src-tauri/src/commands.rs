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
}

impl AppState {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder: Mutex::new(folder),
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
