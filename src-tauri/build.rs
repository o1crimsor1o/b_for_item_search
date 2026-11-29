const COMMANDS: &[&str] = &[
    "current_folder",
    "pick_folder",
    "load_inventory",
    "pick_source",
    "refresh_inventory",
    "open_wiki_page",
    "open_better_inventory_config",
    "preview_better_inventory_config",
    "apply_better_inventory_config",
];

fn main() {
    // Declaring an app manifest makes every app command deny-by-default; each
    // must then be granted explicitly in capabilities/main.json.
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
