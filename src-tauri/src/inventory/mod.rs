//! Reads a folder of Invent-O-Matic-Stash dumps and merges them into a single
//! per-item, per-character comparison.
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

const UNNAMED_ITEM: &str = "(unnamed item)";
const UNNAMED_CHARACTER: &str = "(unnamed character)";

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_file_bytes: u64,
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

#[derive(Debug)]
pub struct LoadedDump {
    pub file_name: String,
    pub modified: Option<SystemTime>,
    pub dump: Dump,
}

/// Fails only if `dir` itself cannot be listed; per-file problems become warnings.
pub fn load_folder(dir: &Path, limits: &Limits) -> io::Result<Comparison> {
    let (dumps, mut warnings) = read_dumps(dir, limits)?;
    let mut comparison = build_comparison(dumps);
    warnings.append(&mut comparison.warnings);
    comparison.warnings = warnings;
    Ok(comparison)
}

struct Candidate {
    path: std::path::PathBuf,
    file_name: String,
    modified: Option<SystemTime>,
}

/// The mod writes JSON into `.ini` files (e.g. `itemsmod.ini`).
const DUMP_EXTENSIONS: &[&str] = &["json", "ini"];

/// Considers only regular dump files directly inside `dir`. Symlinks are
/// skipped so a dump folder cannot be used to pull in files from elsewhere.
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

fn too_large(file_name: &str, limits: &Limits) -> String {
    format!(
        "{file_name}: skipped, larger than {} MB",
        limits.max_file_bytes / (1024 * 1024)
    )
}

/// Re-checks the opened handle and caps the read, because the file can change
/// between the directory scan and the open.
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

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ItemKey {
    name: String,
    item_type: ItemType,
    legendary: Option<LegendaryKey>,
}

/// Legendary items with different rolls are different items to the player, so
/// they are kept on separate rows.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct LegendaryKey {
    stars: Option<u64>,
    item_level: Option<u64>,
    effects: Vec<String>,
}

#[derive(Clone, Copy)]
enum Location {
    Inventory,
    Stash,
}

/// When a character appears in several dumps, the most recently modified dump
/// wins (ties broken by file name, so the result is deterministic).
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

/// Legendary mods are named with one leading `¬` per star, e.g. `¬¬¬¬ Bully's`.
fn split_star_markers(text: &str) -> (u64, &str) {
    let text = text.trim();
    let rest = text.trim_start_matches('¬');
    let stars = text[..text.len() - rest.len()].chars().count() as u64;
    (stars, rest.trim_start())
}

fn unix_ms(time: SystemTime) -> Option<u64> {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
}

#[cfg(test)]
mod tests;
