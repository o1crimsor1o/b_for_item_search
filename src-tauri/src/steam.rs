use std::path::{Path, PathBuf};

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

#[cfg(not(any(windows, target_os = "linux")))]
fn roots() -> Vec<PathBuf> {
    Vec::new()
}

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

pub fn detected_installation() -> Option<(&'static str, PathBuf)> {
    installations().next()
}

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

#[cfg(test)]
mod tests {
    use super::*;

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
