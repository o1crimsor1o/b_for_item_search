//! Cargo build script.
//!
//! Embeds build metadata (library versions from `Cargo.lock`, Git revision,
//! target, profile, and compiler version) as `BUILD_*` environment variables
//! that the About dialog reports, and, for the desktop feature, runs
//! `tauri-build` with an explicit app-command manifest.

use std::{env, fs, process::Command};

/// Every IPC command the webview may invoke.
///
/// Must match `tauri::generate_handler!` in `src/lib.rs`, and each entry needs
/// an `allow-<kebab-name>` permission in `capabilities/main.json`.
#[cfg(feature = "desktop")]
const COMMANDS: &[&str] = &[
    "current_folder",
    "pick_folder",
    "load_inventory",
    "inventory_categories",
    "view_inventory",
    "pick_source",
    "current_source",
    "refresh_inventory",
    "open_wiki_page",
    "item_image",
    "change_item_image",
    "save_export",
    "remove_snapshot",
    "backup_snapshots",
    "restore_snapshots",
    "diagnostics",
    "system_info",
    "preview_source",
];

/// Runs `program` with `args` and returns its trimmed standard output.
///
/// Returns `None` when the program cannot be started or exits unsuccessfully,
/// so missing tools such as `git` degrade to "unavailable" instead of failing
/// the build.
fn output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Emits the `BUILD_LIBRARIES`, `BUILD_REVISION`, `BUILD_TARGET`,
/// `BUILD_PROFILE`, and `BUILD_RUSTC` compile-time variables.
///
/// Also registers `Cargo.lock` and the current Git `HEAD` and branch ref as
/// rerun triggers so the embedded revision follows new commits.
///
/// # Panics
///
/// Panics when `Cargo.lock` cannot be read or Cargo omits `TARGET` or
/// `PROFILE`, both of which indicate a broken build environment.
fn build_info() {
    println!("cargo:rerun-if-changed=Cargo.lock");
    let lock = fs::read_to_string("Cargo.lock").expect("read Cargo.lock");
    let names = [
        #[cfg(feature = "desktop")]
        "tauri",
        #[cfg(feature = "desktop")]
        "tauri-build",
        #[cfg(feature = "desktop")]
        "tauri-plugin-dialog",
        #[cfg(feature = "desktop")]
        "image",
        #[cfg(feature = "desktop")]
        "wry",
        #[cfg(feature = "desktop")]
        "tao",
        "serde",
        "serde_json",
        "sha2",
        "uuid",
        "tempfile",
        "time",
        "dirs",
        #[cfg(feature = "tui")]
        "crossterm",
        #[cfg(feature = "tui")]
        "ratatui",
        "regex",
    ];
    let mut versions = Vec::new();
    for package in lock.split("[[package]]").skip(1) {
        let field = |key: &str| {
            package.lines().find_map(|line| {
                let (name, value) = line.split_once(" = ")?;
                (name == key).then(|| value.trim_matches('"'))
            })
        };
        if let (Some(name), Some(version)) = (field("name"), field("version")) {
            if names.contains(&name) {
                versions.push(format!("{name} {version}"));
            }
        }
    }
    println!("cargo:rustc-env=BUILD_LIBRARIES={}", versions.join(", "));
    let revision = output("git", &["rev-parse", "--short=12", "HEAD"]);
    if revision.is_some() {
        let reference = output("git", &["symbolic-ref", "-q", "HEAD"]);
        for name in std::iter::once("HEAD").chain(reference.as_deref()) {
            if let Some(path) = output("git", &["rev-parse", "--git-path", name]) {
                if std::path::Path::new(&path).exists() {
                    println!("cargo:rerun-if-changed={path}");
                }
            }
        }
    }
    println!(
        "cargo:rustc-env=BUILD_REVISION={}",
        revision.as_deref().unwrap_or("unavailable")
    );
    for (name, value) in [
        ("BUILD_TARGET", env::var("TARGET")),
        ("BUILD_PROFILE", env::var("PROFILE")),
    ] {
        println!(
            "cargo:rustc-env={name}={}",
            value.expect("Cargo build environment")
        );
    }
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = output(&rustc, &["--version"]);
    println!(
        "cargo:rustc-env=BUILD_RUSTC={}",
        version.as_deref().unwrap_or("unavailable")
    );
}

/// Build-script entry point.
fn main() {
    build_info();
    #[cfg(feature = "desktop")]
    desktop_manifest();
}

/// Runs `tauri-build` with an app manifest listing [`COMMANDS`].
///
/// # Panics
///
/// Panics when `tauri-build` fails, which aborts the build with its message.
#[cfg(feature = "desktop")]
fn desktop_manifest() {
    // Older Tauri CLIs set this even for Linux targets. The setting only affects
    // MSVC, so discard it on other targets before tauri-build reads it.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        env::remove_var("STATIC_VCRUNTIME");
    }
    // Declaring an app manifest makes every app command deny-by-default; each
    // must then be granted explicitly in capabilities/main.json.
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
