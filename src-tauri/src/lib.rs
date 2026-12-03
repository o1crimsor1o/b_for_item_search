#[cfg(feature = "desktop")]
mod commands;
mod diagnostics;
mod import;
pub mod inventory;
#[cfg(feature = "desktop")]
mod item_images;
mod settings;
mod snapshots;
mod steam;
#[cfg(feature = "tui")]
pub mod tui;
mod wiki;
mod workflow;

#[cfg(feature = "desktop")]
use tauri::Manager;

#[cfg(feature = "desktop")]
pub fn run() {
    let context = tauri::generate_context!();
    let _instance = match settings::lock_instance() {
        Ok(instance) => instance,
        Err(message) => {
            show_startup_error(context, message);
            return;
        }
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let folder = settings::load_folder();
            app.manage(commands::AppState::new(folder));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::current_folder,
            commands::pick_folder,
            commands::load_inventory,
            commands::inventory_categories,
            commands::view_inventory,
            commands::pick_source,
            commands::current_source,
            commands::refresh_inventory,
            commands::open_wiki_page,
            commands::item_image,
            commands::change_item_image,
            commands::save_export,
            commands::remove_snapshot,
            commands::backup_snapshots,
            commands::restore_snapshots,
            commands::diagnostics,
            commands::system_info,
            commands::preview_source,
        ])
        .run(context)
        .expect("failed to run B for Brahmin Item Search");
}

#[cfg(feature = "desktop")]
fn show_startup_error(mut context: tauri::Context<tauri::Wry>, message: String) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

    eprintln!("{message}");
    context.config_mut().app.windows.clear();
    let _ = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            app.dialog()
                .message(message)
                .title("B for Brahmin Item Search")
                .kind(MessageDialogKind::Error)
                .show(move |_| handle.exit(1));
            Ok(())
        })
        .run(context);
}
