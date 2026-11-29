mod commands;
mod config;
mod import;
pub mod inventory;
mod settings;
mod steam;
mod wiki;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let folder = settings::load_folder(app.handle());
            app.manage(commands::AppState::new(folder));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::current_folder,
            commands::pick_folder,
            commands::load_inventory,
            commands::pick_source,
            commands::refresh_inventory,
            commands::open_wiki_page,
            commands::open_better_inventory_config,
            commands::preview_better_inventory_config,
            commands::apply_better_inventory_config,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run B for Brahmin Item Search");
}
