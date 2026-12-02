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

#[derive(Debug, Deserialize)]
pub struct Dump {
    #[serde(rename = "_inventoryViewerImport", default)]
    pub import_metadata: Option<Value>,
    #[serde(rename = "characterInventories")]
    pub character_inventories: BTreeMap<String, CharacterInventory>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CharacterInventory {
    #[serde(
        rename = "playerInventory",
        default,
        deserialize_with = "lenient_items"
    )]
    pub player_inventory: Vec<RawItem>,
    #[serde(rename = "stashInventory", default, deserialize_with = "lenient_items")]
    pub stash_inventory: Vec<RawItem>,
    #[serde(
        rename = "CharacterInfoData",
        default,
        deserialize_with = "lenient_struct"
    )]
    pub character_info: CharacterInfo,
}

#[derive(Debug, Default, Deserialize)]
pub struct CharacterInfo {
    #[serde(default, deserialize_with = "lenient_u64")]
    pub level: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RawItem {
    #[serde(default, deserialize_with = "lenient_string")]
    pub text: Option<String>,
    #[serde(default, deserialize_with = "lenient_u64")]
    pub count: Option<u64>,
    #[serde(rename = "filterFlag", default, deserialize_with = "lenient_u64")]
    pub filter_flag: Option<u64>,
    #[serde(rename = "isLegendary", default, deserialize_with = "lenient_bool")]
    pub is_legendary: bool,
    #[serde(
        rename = "numLegendaryStars",
        default,
        deserialize_with = "lenient_u64"
    )]
    pub legendary_stars: Option<u64>,
    #[serde(rename = "itemLevel", default, deserialize_with = "lenient_u64")]
    pub item_level: Option<u64>,
    #[serde(
        rename = "ItemCardEntries",
        default,
        deserialize_with = "lenient_card_entries"
    )]
    pub card_entries: Vec<CardEntry>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CardEntry {
    #[serde(default, deserialize_with = "lenient_string")]
    pub text: Option<String>,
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub characters: Vec<CharacterSummary>,
    pub items: Vec<ItemRow>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CharacterSummary {
    pub record_id: Option<String>,
    pub name: String,
    pub level: Option<u64>,
    pub file: String,
    pub updated_unix_ms: Option<u64>,
    pub managed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemRow {
    pub wiki_page: Option<u32>,
    pub name: String,
    pub item_type: ItemType,
    pub legendary: bool,
    pub stars: Option<u64>,
    pub item_level: Option<u64>,
    pub effects: Vec<String>,
    pub holdings: BTreeMap<String, Holding>,
    pub total: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Holding {
    pub inventory: u64,
    pub stash: u64,
}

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

fn lenient_bool<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    Ok(match Value::deserialize(de)? {
        Value::Bool(b) => b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => s.eq_ignore_ascii_case("true"),
        _ => false,
    })
}

fn lenient_string<'de, D: Deserializer<'de>>(de: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(de)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

/// Drops individual malformed entries rather than failing the whole array.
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

fn lenient_struct<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + for<'a> Deserialize<'a>,
{
    Ok(serde_json::from_value(Value::deserialize(de)?).unwrap_or_default())
}

fn lenient_items<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<RawItem>, D::Error> {
    lenient_vec(de)
}

fn lenient_card_entries<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<CardEntry>, D::Error> {
    lenient_vec(de)
}
