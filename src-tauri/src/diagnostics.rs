//! Local, size-capped diagnostics. Callers supply fixed event names and vetted details.
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

const MAX_LOG_BYTES: u64 = 128 * 1024;

fn path() -> Option<PathBuf> {
    crate::settings::config_dir().map(|dir| dir.join("diagnostics.log"))
}

pub fn record(category: &'static str, event: &'static str, detail: Option<&'static str>) {
    let Ok(_guard) = crate::settings::lock("diagnostics.lock") else {
        return;
    };
    let Some(path) = path() else { return };
    let time = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let detail = detail.unwrap_or("");
    let entry = format!("{time}\t{category}\t{event}\t{detail}\r\n");
    let metadata = fs::symlink_metadata(&path);
    if metadata
        .as_ref()
        .is_ok_and(|meta| !crate::import::regular(meta))
    {
        return;
    }
    if metadata.is_ok_and(|meta| meta.len() + entry.len() as u64 > MAX_LOG_BYTES) {
        // Keep one previous segment and replace it only after a successful rotation.
        if fs::rename(&path, path.with_extension("previous.log")).is_err() {
            return;
        }
    }
    let _ = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| file.write_all(entry.as_bytes()));
}

pub fn read_log() -> String {
    let Ok(_guard) = crate::settings::lock("diagnostics.lock") else {
        return String::new();
    };
    let Some(path) = path() else {
        return String::new();
    };
    let mut bytes = Vec::new();
    for path in [path.with_extension("previous.log"), path] {
        if let Ok(file) = crate::import::open_regular(&path) {
            let _ = file.take(MAX_LOG_BYTES).read_to_end(&mut bytes);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn validation_detail(error: &str) -> &'static str {
    if error.starts_with("Invalid dump JSON:") {
        return "JSON syntax, duplicate keys, or structural limits";
    }
    match error {
        "Character names do not match" => "CharacterInfoData.name must match the character key",
        "Invalid character level" => "CharacterInfoData.level must be a positive integer",
        "Expected exactly one character" => "characterInventories must contain one character",
        "Expected an Invent-O-Matic-Extractor dump with a numeric version" => {
            "modName or numeric version"
        }
        "Expected an array in playerInventory" => "playerInventory must be an array",
        "Expected an array in stashInventory" => "stashInventory must be an array",
        "Invalid item name or filterFlag in playerInventory" => {
            "playerInventory item text or filterFlag"
        }
        "Invalid item name or filterFlag in stashInventory" => {
            "stashInventory item text or filterFlag"
        }
        "Invalid count in playerInventory" | "Invalid count in stashInventory" => {
            "count must be a nonnegative integer within range"
        }
        "Invalid itemLevel in playerInventory" | "Invalid itemLevel in stashInventory" => {
            "itemLevel must be a nonnegative integer within range"
        }
        "Invalid numLegendaryStars in playerInventory"
        | "Invalid numLegendaryStars in stashInventory" => {
            "numLegendaryStars must be a nonnegative integer within range"
        }
        "Invalid item fields in playerInventory" | "Invalid item fields in stashInventory" => {
            "isLegendary, ItemCardEntries, or weight has an invalid type or value"
        }
        "Dump exceeds 20 MiB" => "source exceeds the size limit",
        "Dump exceeds 200,000 items" => "source exceeds the item limit",
        _ => "file access, source stability, or character filename",
    }
}

pub fn system_info() -> String {
    let detected = crate::steam::detected_installation();
    let manual = crate::settings::load_source();
    let selected = manual.or_else(|| crate::steam::candidates().into_iter().next());
    let size = selected
        .as_deref()
        .and_then(|path| fs::symlink_metadata(path).ok())
        .filter(crate::import::regular)
        .map_or_else(
            || "unavailable".into(),
            |meta| format!("{} bytes", meta.len()),
        );
    let (flavor, install) = detected.map_or_else(
        || ("unavailable", "unavailable".into()),
        |(flavor, path)| (flavor, path.display().to_string()),
    );
    format!(
        "{}\n\nSteam flavor: {flavor}\nDetected Fallout 76 install: {install}\nDump size: {size}",
        build_info(),
    )
}

pub fn build_info() -> String {
    #[cfg(feature = "desktop")]
    let webview = tauri::webview_version().unwrap_or_else(|_| "unavailable".into());
    #[cfg(not(feature = "desktop"))]
    let webview = "Terminal build";
    let memory = resident_bytes().map_or_else(
        || "unavailable".into(),
        |bytes| format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)),
    );
    let os = os_name();
    format!(
        "B for Brahmin Item Search {}\nRepository: {}\nGit revision: {}\nBuild: {} ({})\nCompiler: {}\nOS: {os} ({})\nWebview runtime: {webview}\nMain process resident memory: {memory}\nLibraries: {}",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_REPOSITORY"),
        env!("BUILD_REVISION"),
        env!("BUILD_TARGET"),
        env!("BUILD_PROFILE"),
        env!("BUILD_RUSTC"),
        std::env::consts::ARCH,
        env!("BUILD_LIBRARIES"),
    )
}

fn os_name() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(release) = fs::read_to_string("/etc/os-release") {
        if let Some(name) = release
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        {
            return name.trim_matches('"').to_owned();
        }
    }
    std::env::consts::OS.to_owned()
}

#[cfg(target_os = "linux")]
fn resident_bytes() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let rss = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    rss.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(windows)]
fn resident_bytes() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&counters) as u32;
    counters.cb = size;
    // The current process pseudo-handle is valid and the buffer lives through the call.
    let success = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (success != 0).then_some(counters.WorkingSetSize as u64)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn resident_bytes() -> Option<u64> {
    None
}
