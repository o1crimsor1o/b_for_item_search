//! Serde shapes for Invent-O-Matic-Stash JSON dumps (input) and the
//! cross-character comparison sent to the UI (output).
//!
//! Input parsing is deliberately lenient: the dump format is produced by a game
//! mod and is not versioned, so unknown fields are ignored and scalar fields
//! tolerate wrong types instead of rejecting the whole file.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::types::ItemType;

/// One parsed dump file.
#[derive(Debug, Deserialize)]
pub struct Dump {
    /// Snapshot metadata the app adds to dumps it imports (identity, source
    /// fingerprint, hashes, import time). Absent in raw extractor output.
    #[serde(rename = "_inventoryViewerImport", default)]
    pub import_metadata: Option<Value>,
    /// Inventories keyed by character name; the mod writes one character per dump.
    #[serde(rename = "characterInventories")]
    pub character_inventories: BTreeMap<String, CharacterInventory>,
}

/// One character's carried items, stash items, and profile.
#[derive(Debug, Default, Deserialize)]
pub struct CharacterInventory {
    /// Items the character carries.
    #[serde(
        rename = "playerInventory",
        default,
        deserialize_with = "lenient_items"
    )]
    pub player_inventory: Vec<RawItem>,
    /// Items in the character's stash box.
    #[serde(rename = "stashInventory", default, deserialize_with = "lenient_items")]
    pub stash_inventory: Vec<RawItem>,
    /// Character profile; a malformed object becomes the default.
    #[serde(
        rename = "CharacterInfoData",
        default,
        deserialize_with = "lenient_struct"
    )]
    pub character_info: CharacterInfo,
}

/// The subset of `CharacterInfoData` the app uses.
#[derive(Debug, Default, Deserialize)]
pub struct CharacterInfo {
    #[serde(default, deserialize_with = "lenient_u64")]
    /// Character level, when present and numeric.
    pub level: Option<u64>,
}

/// One inventory or stash entry as the mod writes it.
#[derive(Debug, Default, Deserialize)]
pub struct RawItem {
    #[serde(default, deserialize_with = "lenient_string")]
    /// Display name, possibly prefixed with `¬` star markers on legendary mods.
    pub text: Option<String>,
    /// Stack size; treated as `1` when missing.
    #[serde(default, deserialize_with = "lenient_u64")]
    pub count: Option<u64>,
    /// Category bitmask; see [`ItemType::from_filter_flag`].
    #[serde(rename = "filterFlag", default, deserialize_with = "lenient_u64")]
    pub filter_flag: Option<u64>,
    /// Whether the game marks the item legendary. False for legendary mods.
    #[serde(rename = "isLegendary", default, deserialize_with = "lenient_bool")]
    pub is_legendary: bool,
    /// Star count for legendary items; `0` or missing for legendary mods.
    #[serde(
        rename = "numLegendaryStars",
        default,
        deserialize_with = "lenient_u64"
    )]
    pub legendary_stars: Option<u64>,
    /// Item level; only kept for items with `isLegendary` set.
    #[serde(rename = "itemLevel", default, deserialize_with = "lenient_u64")]
    pub item_level: Option<u64>,
    /// Item card rows; the `DESC` row holds legendary effects.
    #[serde(
        rename = "ItemCardEntries",
        default,
        deserialize_with = "lenient_card_entries"
    )]
    pub card_entries: Vec<CardEntry>,
}

/// One label/value row from an item card.
#[derive(Debug, Default, Deserialize)]
pub struct CardEntry {
    #[serde(default, deserialize_with = "lenient_string")]
    /// Row label, such as `DESC`.
    pub text: Option<String>,
    /// Row content.
    #[serde(default, deserialize_with = "lenient_string")]
    pub value: Option<String>,
}

impl RawItem {
    /// Legendary effects from the item card's `DESC` entry. The game writes one
    /// effect per line, suffixed with `¬` star markers or a `§` unique marker.
    pub fn legendary_effects(&self) -> Vec<String> {
        self.card_entries
            .iter()
            .find(|entry| entry.text.as_deref() == Some("DESC"))
            .and_then(|entry| entry.value.as_deref())
            .map(|desc| {
                desc.lines()
                    .map(|line| {
                        line.trim_end_matches(|c: char| c == '¬' || c == '§' || c.is_whitespace())
                            .trim()
                    })
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The merged view of each character's preferred snapshot (app-imported
/// first, then newest).
///
/// Serialized in camelCase for the webview.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    /// One entry per character, ordered by lowercase name.
    pub characters: Vec<CharacterSummary>,
    /// One row per distinct item, ordered by lowercase name.
    pub items: Vec<ItemRow>,
    /// Human-readable problems found while scanning and parsing the folder.
    pub warnings: Vec<String>,
}

/// The character a snapshot belongs to and where it came from.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterSummary {
    /// Snapshot UUID from version 1 import metadata; `None` for raw extractor
    /// files or a missing or malformed ID.
    pub record_id: Option<String>,
    /// Character name as written in the dump.
    pub name: String,
    /// Character level, when known.
    pub level: Option<u64>,
    /// File name of the dump inside the selected folder.
    pub file: String,
    /// Import time for app-imported snapshots, otherwise the file's
    /// modification time, in Unix milliseconds.
    pub updated_unix_ms: Option<u64>,
    /// Whether the app imported this snapshot (version 1 import metadata).
    pub managed: bool,
}

/// One distinct item and how many of it each character holds.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRow {
    /// Catalogued Fallout Wiki page ID, when the item is in the bundled catalog.
    pub wiki_page: Option<u32>,
    /// Trimmed display name with any `¬` star prefix removed, or
    /// `(unnamed item)` when empty.
    pub name: String,
    /// Category from the item's `filterFlag`.
    pub item_type: ItemType,
    /// Whether the item is a legendary item or a starred legendary mod.
    pub legendary: bool,
    /// Legendary star count, when known.
    pub stars: Option<u64>,
    /// Legendary item level, when known and nonzero.
    pub item_level: Option<u64>,
    /// Legendary effect lines with marker suffixes removed.
    pub effects: Vec<String>,
    /// Quantities keyed by character name.
    pub holdings: BTreeMap<String, Holding>,
    /// Saturating sum of all holdings in both locations.
    pub total: u64,
}

/// How many of an item one character holds, split by location.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Holding {
    /// Quantity carried.
    pub inventory: u64,
    /// Quantity in the stash.
    pub stash: u64,
}

/// Reads a non-negative integer, accepting numeric strings and truncating
/// non-negative finite floats. Anything else becomes `None`.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_u64<'de, D: Deserializer<'de>>(de: D) -> Result<Option<u64>, D::Error> {
    Ok(match Value::deserialize(de)? {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f as u64)
        }),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

/// Reads a boolean, treating nonzero numbers and the string `"true"` (any
/// case) as true. Anything else is false.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_bool<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    Ok(match Value::deserialize(de)? {
        Value::Bool(b) => b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => s.eq_ignore_ascii_case("true"),
        _ => false,
    })
}

/// Reads a string, stringifying numbers and booleans. Anything else becomes
/// `None`.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_string<'de, D: Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(de)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

/// Reads an array, dropping individual malformed entries rather than failing
/// the whole array. A non-array value becomes an empty vector.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_vec<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: for<'a> Deserialize<'a>,
{
    Ok(match Value::deserialize(de)? {
        Value::Array(values) => values
            .into_iter()
            .filter_map(|value| serde_json::from_value(value).ok())
            .collect(),
        _ => Vec::new(),
    })
}

/// Reads an object, falling back to `T::default()` when it does not match.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_struct<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + for<'a> Deserialize<'a>,
{
    Ok(serde_json::from_value(Value::deserialize(de)?).unwrap_or_default())
}

/// [`lenient_vec`] specialized for item arrays, for use in `deserialize_with`.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_items<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<RawItem>, D::Error> {
    lenient_vec(de)
}

/// [`lenient_vec`] specialized for item card rows, for use in `deserialize_with`.
///
/// # Errors
///
/// Fails only when the input is not valid JSON.
fn lenient_card_entries<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<CardEntry>, D::Error> {
    lenient_vec(de)
}
