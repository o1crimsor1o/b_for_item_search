//! Reads a folder of Invent-O-Matic-Stash dumps and merges them into a single
//! per-item, per-character comparison.
//!
//! Loading happens in two steps: [`read_dumps`] scans the folder under
//! [`Limits`] and parses each file, and [`build_comparison`] keeps one
//! snapshot per character (app-imported first, then newest) and groups items
//! into [`ItemRow`]s.
//!
//! This module has no Tauri dependency so it can be tested in isolation.

pub mod export;
pub mod model;
pub mod types;
pub mod view;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use model::{CharacterInventory, CharacterSummary, Comparison, Dump, Holding, ItemRow, RawItem};
use types::ItemType;

/// Name shown for items whose dump name is blank.
const UNNAMED_ITEM: &str = "(unnamed item)";
/// Name shown for characters whose dump name is blank.
const UNNAMED_CHARACTER: &str = "(unnamed character)";

/// Resource caps applied while scanning a dump folder.
///
/// The default allows 100 files of up to 32 MiB each.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Largest dump file read, in bytes; larger files are skipped with a warning.
    pub max_file_bytes: u64,
    /// Most dump files read; only the most recently modified are kept.
    pub max_files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_file_bytes: 32 * 1024 * 1024,
            max_files: 100,
        }
    }
}

/// A successfully parsed dump and the file it came from.
#[derive(Debug)]
pub struct LoadedDump {
    /// File name inside the scanned folder.
    pub file_name: String,
    /// File modification time, when the platform reports one.
    pub modified: Option<SystemTime>,
    /// Parsed contents.
    pub dump: Dump,
}

/// Scans `dir` and builds its comparison, with scan warnings listed before
/// comparison warnings.
///
/// # Errors
///
/// Fails only if `dir` itself cannot be listed; per-file problems become warnings.
pub fn load_folder(dir: &Path, limits: &Limits) -> io::Result<Comparison> {
    let (dumps, mut warnings) = read_dumps(dir, limits)?;
    let mut comparison = build_comparison(dumps);
    warnings.append(&mut comparison.warnings);
    comparison.warnings = warnings;
    Ok(comparison)
}

/// A dump file that passed the metadata checks and awaits reading.
struct Candidate {
    /// Full path of the file.
    path: std::path::PathBuf,
    /// File name used in warnings and summaries.
    file_name: String,
    /// Modification time used to rank candidates.
    modified: Option<SystemTime>,
}

/// The mod writes JSON into `.ini` files (e.g. `itemsmod.ini`).
const DUMP_EXTENSIONS: &[&str] = &["json", "ini"];

/// Reads and parses every dump file directly inside `dir`.
///
/// Returns the parsed dumps and warnings: one for each dump file that could
/// not be used, plus one when the file-count cap drops files. Entries that
/// are neither files nor links, such as folders, are ignored silently.
/// Matching uses the extension case-insensitively. Files are ranked newest
/// first (ties by name) before the [`Limits::max_files`] cut.
///
/// Considers only regular dump files directly inside `dir`. Symlinks are
/// skipped so a dump folder cannot be used to pull in files from elsewhere.
///
/// # Errors
///
/// Fails only if `dir` itself cannot be listed; per-file problems become
/// warnings.
pub fn read_dumps(dir: &Path, limits: &Limits) -> io::Result<(Vec<LoadedDump>, Vec<String>)> {
    let mut warnings = Vec::new();
    let mut candidates = Vec::new();

    for entry in fs::read_dir(dir)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                warnings.push(format!("Could not read a folder entry: {err}"));
                continue;
            }
        };
        let path = entry.path();
        let is_dump = path.extension().is_some_and(|ext| {
            DUMP_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        });
        if !is_dump {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().into_owned();

        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(err) => {
                warnings.push(format!(
                    "{file_name}: skipped, could not read metadata ({err})"
                ));
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            warnings.push(format!("{file_name}: skipped, links are not followed"));
            continue;
        }
        if !metadata.is_file() {
            continue;
        }
        if metadata.len() > limits.max_file_bytes {
            warnings.push(too_large(&file_name, limits));
            continue;
        }
        candidates.push(Candidate {
            path,
            file_name,
            modified: metadata.modified().ok(),
        });
    }

    candidates.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    if candidates.len() > limits.max_files {
        warnings.push(format!(
            "Only the {} most recent of {} dump files were loaded",
            limits.max_files,
            candidates.len()
        ));
        candidates.truncate(limits.max_files);
    }

    let mut dumps = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        match read_capped(&candidate.path, limits.max_file_bytes) {
            Ok(Some(bytes)) => match serde_json::from_slice::<Dump>(&bytes) {
                Ok(dump) => dumps.push(LoadedDump {
                    file_name: candidate.file_name,
                    modified: candidate.modified,
                    dump,
                }),
                Err(err) => warnings.push(format!(
                    "{}: skipped, not an Invent-O-Matic dump ({err})",
                    candidate.file_name
                )),
            },
            Ok(None) => warnings.push(too_large(&candidate.file_name, limits)),
            Err(err) => warnings.push(format!(
                "{}: skipped, could not be read ({err})",
                candidate.file_name
            )),
        }
    }

    Ok((dumps, warnings))
}

/// Formats the warning for a file over [`Limits::max_file_bytes`].
fn too_large(file_name: &str, limits: &Limits) -> String {
    format!(
        "{file_name}: skipped, larger than {} MB",
        limits.max_file_bytes / (1024 * 1024)
    )
}

/// Reads `path` if it is still a regular file of at most `max_bytes`.
///
/// Returns `Ok(None)` when the file is over the cap.
///
/// Re-checks the opened handle and caps the read, because the file can change
/// between the directory scan and the open.
///
/// # Errors
///
/// Fails when the file cannot be opened safely, is no longer a regular file,
/// or cannot be read.
fn read_capped(path: &Path, max_bytes: u64) -> io::Result<Option<Vec<u8>>> {
    let file = crate::import::open_regular(path).map_err(io::Error::other)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if metadata.len() > max_bytes {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(bytes))
}

/// Identity that decides which raw items merge into one [`ItemRow`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ItemKey {
    /// Display name after star-marker removal.
    name: String,
    /// Item category.
    item_type: ItemType,
    /// Roll details for legendary items; `None` for ordinary items.
    legendary: Option<LegendaryKey>,
}

/// Legendary items with different rolls are different items to the player, so
/// they are kept on separate rows.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct LegendaryKey {
    /// Star count, when known.
    stars: Option<u64>,
    /// Item level, when known and nonzero.
    item_level: Option<u64>,
    /// Legendary effect lines.
    effects: Vec<String>,
}

/// Where a raw item was found.
#[derive(Clone, Copy)]
enum Location {
    /// Carried by the character.
    Inventory,
    /// Stored in the stash box.
    Stash,
}

/// Merges parsed dumps into one comparison.
///
/// Characters are matched case-insensitively. When a character appears in
/// several dumps, a snapshot with import metadata beats raw extractor output,
/// then the most recently modified dump wins, with ties broken by file name
/// so the result is deterministic.
pub fn build_comparison(mut dumps: Vec<LoadedDump>) -> Comparison {
    dumps.sort_by(|a, b| {
        a.dump
            .import_metadata
            .is_some()
            .cmp(&b.dump.import_metadata.is_some())
            .then_with(|| a.modified.cmp(&b.modified))
            .then_with(|| a.file_name.cmp(&b.file_name))
    });

    let mut latest: BTreeMap<String, (CharacterSummary, CharacterInventory)> = BTreeMap::new();
    for loaded in dumps {
        let updated_unix_ms = loaded.modified.and_then(unix_ms);
        for (name, inventory) in loaded.dump.character_inventories {
            let name = if name.trim().is_empty() {
                UNNAMED_CHARACTER.to_owned()
            } else {
                name
            };
            let metadata = loaded
                .dump
                .import_metadata
                .as_ref()
                .filter(|meta| meta["version"] == 1);
            let summary = CharacterSummary {
                record_id: metadata.and_then(crate::snapshots::record_id),
                name: name.clone(),
                level: inventory.character_info.level,
                file: loaded.file_name.clone(),
                updated_unix_ms: metadata
                    .and_then(|meta| meta["importedUnixMs"].as_u64())
                    .or(updated_unix_ms),
                managed: loaded
                    .dump
                    .import_metadata
                    .as_ref()
                    .is_some_and(|metadata| metadata["version"] == 1),
            };
            latest.insert(name.to_lowercase(), (summary, inventory));
        }
    }

    let mut rows: BTreeMap<ItemKey, ItemRow> = BTreeMap::new();
    let mut characters = Vec::with_capacity(latest.len());
    for (_, (summary, inventory)) in latest {
        let name = &summary.name;
        for item in &inventory.player_inventory {
            add_item(&mut rows, name, item, Location::Inventory);
        }
        for item in &inventory.stash_inventory {
            add_item(&mut rows, name, item, Location::Stash);
        }
        characters.push(summary);
    }

    let mut items: Vec<ItemRow> = rows.into_values().collect();
    items.sort_by_cached_key(|row| row.name.to_lowercase());

    Comparison {
        characters,
        items,
        warnings: Vec::new(),
    }
}

/// Adds `item`'s count to the row for its [`ItemKey`] under `character` and
/// `location`, creating the row on first sight. Counts saturate.
fn add_item(
    rows: &mut BTreeMap<ItemKey, ItemRow>,
    character: &str,
    item: &RawItem,
    location: Location,
) {
    let (marked_stars, name) = split_star_markers(item.text.as_deref().unwrap_or(""));
    let name = if name.is_empty() { UNNAMED_ITEM } else { name }.to_owned();
    let item_type = ItemType::from_filter_flag(item.filter_flag.unwrap_or(0));
    let legendary = (item.is_legendary || marked_stars > 0).then(|| LegendaryKey {
        stars: item
            .legendary_stars
            .filter(|&stars| stars > 0)
            .or((marked_stars > 0).then_some(marked_stars)),
        item_level: item
            .is_legendary
            .then_some(item.item_level)
            .flatten()
            .filter(|&level| level > 0),
        effects: item.legendary_effects(),
    });
    let count = item.count.unwrap_or(1);

    let key = ItemKey {
        name,
        item_type,
        legendary,
    };
    let row = rows.entry(key.clone()).or_insert_with(|| ItemRow {
        wiki_page: crate::wiki::page(item_type, &key.name),
        name: key.name,
        item_type,
        legendary: key.legendary.is_some(),
        stars: key.legendary.as_ref().and_then(|l| l.stars),
        item_level: key.legendary.as_ref().and_then(|l| l.item_level),
        effects: key.legendary.map(|l| l.effects).unwrap_or_default(),
        holdings: BTreeMap::new(),
        total: 0,
    });

    let holding: &mut Holding = row.holdings.entry(character.to_owned()).or_default();
    match location {
        Location::Inventory => holding.inventory = holding.inventory.saturating_add(count),
        Location::Stash => holding.stash = holding.stash.saturating_add(count),
    }
    row.total = row.total.saturating_add(count);
}

/// Splits leading `¬` star markers from a trimmed item name.
///
/// Legendary mods are named with one leading `¬` per star, e.g. `¬¬¬¬ Bully's`,
/// which returns `(4, "Bully's")`.
fn split_star_markers(text: &str) -> (u64, &str) {
    let text = text.trim();
    let rest = text.trim_start_matches('¬');
    let stars = text[..text.len() - rest.len()].chars().count() as u64;
    (stars, rest.trim_start())
}

/// Converts `time` to Unix milliseconds; `None` before the epoch or on overflow.
fn unix_ms(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
}

/// Unit tests for scanning and merging dumps.
#[cfg(test)]
mod tests;
