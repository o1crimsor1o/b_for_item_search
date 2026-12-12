//! Steam discovery for the Fallout 76 extractor output.
//!
//! Finds Steam roots for the current platform (native, Flatpak, and Snap on
//! Linux; the registry and the default install path on Windows), expands each
//! root into its library folders, and keeps libraries that contain
//! `Fallout76.exe`. Invent-O-Matic-Stash writes `itemsmod.ini` either under
//! `Data/` or next to the executable; both locations become refresh candidates.

use std::path::{Path, PathBuf};

/// Returns `root` followed by every extra library folder listed in its
/// `steamapps/libraryfolders.vdf`.
///
/// Understands both the legacy flat layout (`"1" "path"`) and the modern
/// nested layout (`"path" "..."`). Relative and duplicate paths are dropped.
/// A missing or unreadable file yields only `root`.
fn libraries(root: &Path) -> Vec<PathBuf> {
    let mut result = vec![root.to_owned()];
    if let Ok(text) = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        for line in text.lines() {
            let fields: Vec<_> = line.split('"').collect();
            if fields.len() >= 5
                && fields[2].trim().is_empty()
                && (fields[1] == "path" || fields[1].parse::<u32>().is_ok())
            {
                let path = PathBuf::from(fields[3].replace("\\\\", "\\"));
                if path.is_absolute() && !result.contains(&path) {
                    result.push(path);
                }
            }
        }
    }
    result
}

/// Returns the conventional Steam roots under `$HOME`, including the Flatpak
/// and Snap sandboxes. Paths are not checked for existence here.
#[cfg(target_os = "linux")]
fn roots() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        ".steam/steam",
        ".steam/root",
        ".local/share/Steam",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        ".var/app/com.valvesoftware.Steam/data/Steam",
        "snap/steam/common/.local/share/Steam",
    ]
    .map(|path| home.join(path))
    .to_vec()
}

/// Returns the Steam root recorded in `HKCU\Software\Valve\Steam\SteamPath`,
/// followed by the default `C:\Program Files (x86)\Steam`.
///
/// Queries the registry through `reg.exe` with `CREATE_NO_WINDOW`
/// (`0x08000000`) so no console window flashes in the GUI build.
#[cfg(windows)]
fn roots() -> Vec<PathBuf> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new("reg.exe")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags(0x08000000)
        .output()
        .ok();
    let mut roots = Vec::new();
    if let Some(output) = output.filter(|output| output.status.success()) {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            if let Some((_, value)) = line.split_once("REG_SZ") {
                roots.push(PathBuf::from(value.trim()));
            }
        }
    }
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    roots
}

/// Steam discovery is unsupported on other platforms.
#[cfg(not(any(windows, target_os = "linux")))]
fn roots() -> Vec<PathBuf> {
    Vec::new()
}

/// Yields every Fallout 76 installation as `(flavor, install_dir)`.
///
/// `flavor` labels how Steam was installed (`Windows`, `Native`, `Flatpak`,
/// or `Snap`) for diagnostics. Only directories containing `Fallout76.exe`
/// are yielded, in root and library priority order.
fn installations() -> impl Iterator<Item = (&'static str, PathBuf)> {
    roots()
        .into_iter()
        .flat_map(|root| {
            let flavor = if cfg!(windows) {
                "Windows"
            } else if root
                .components()
                .any(|part| part.as_os_str() == "com.valvesoftware.Steam")
            {
                "Flatpak"
            } else if root.ends_with("snap/steam/common/.local/share/Steam") {
                "Snap"
            } else {
                "Native"
            };
            libraries(&root)
                .into_iter()
                .map(move |library| (flavor, library.join("steamapps/common/Fallout76")))
        })
        .filter(|(_, install)| install.join("Fallout76.exe").is_file())
}

/// Returns the highest-priority Fallout 76 installation, if any.
pub fn detected_installation() -> Option<(&'static str, PathBuf)> {
    installations().next()
}

/// Returns the existing `itemsmod.ini` paths for every installation, in the
/// order Refresh should try them.
///
/// Within one installation the newer file comes first; on a tie or when a
/// timestamp is unavailable, `Data/itemsmod.ini` wins. Existence and
/// timestamps come from `symlink_metadata`, so a link is judged by itself,
/// not by its target.
pub fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (_, install) in installations() {
        let data = install.join("Data/itemsmod.ini");
        let old = install.join("itemsmod.ini");
        let modified = |path: &Path| std::fs::symlink_metadata(path).ok()?.modified().ok();
        let pair = if matches!((modified(&data), modified(&old)), (Some(a), Some(b)) if b > a) {
            [old, data]
        } else {
            [data, old]
        };
        for path in pair {
            if std::fs::symlink_metadata(&path).is_ok() && !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// Unit tests for Steam library discovery.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards parsing of both the legacy and nested `libraryfolders.vdf` layouts.
    #[test]
    fn reads_both_library_layouts() {
        let steam = tempfile::tempdir().unwrap();
        let modern = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        let escaped = |path: &Path| path.to_string_lossy().replace('\\', "\\\\");
        let config = format!(
            "\"libraryfolders\"\n{{\n\"1\" \"{}\"\n\"2\"\n{{\n\"path\" \"{}\"\n}}\n}}",
            escaped(legacy.path()),
            escaped(modern.path()),
        );
        let apps = steam.path().join("steamapps");
        std::fs::create_dir(&apps).unwrap();
        std::fs::write(apps.join("libraryfolders.vdf"), config).unwrap();
        assert_eq!(
            libraries(steam.path()),
            [steam.path(), legacy.path(), modern.path()]
        );
    }
}
