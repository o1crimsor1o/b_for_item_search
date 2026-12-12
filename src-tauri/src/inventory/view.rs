//! Search, filtering, grouping, and sorting shared by the GUI and the TUI.
//!
//! A [`Query`] turns a [`Comparison`] into category [`Group`]s of item
//! indices. Both clients call the same code, so the rows they show and the
//! rows they export always agree.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::inventory::model::{Comparison, Holding, ItemRow};
use crate::inventory::types::ItemType;

/// Display categories in their fixed order, as `(key, label)`.
///
/// Group and `hidden` indices refer to positions in this slice. Bobbleheads
/// and Magazines have no [`ItemType`] of their own; `category` assigns them
/// by name.
pub const CATEGORIES: &[(&str, &str)] = &[
    ("WEAPON", "Weapon"),
    ("ARMOR", "Armor"),
    ("APPAREL", "Apparel"),
    ("FOOD_WATER", "Food & water"),
    ("AID", "Aid"),
    ("BOBBLEHEADS", "Bobbleheads"),
    ("MAGAZINES", "Magazines"),
    ("MISC", "Misc"),
    ("HOLO", "Holotapes"),
    ("NOTES", "Notes & plans"),
    ("JUNK", "Junk"),
    ("MODS", "Mods"),
    ("AMMO", "Ammo"),
    ("OTHER", "Other"),
];

/// Matches an exact star filter in a lowercase query: `stars: 3`, `3 stars`,
/// `3-star`, or `3★`, for one to five stars.
static STARS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bstars?:\s*([1-5])\b|\b([1-5])(?:\s*[-–]\s*|\s+)stars?\b|\b([1-5])\s*★").unwrap()
});
/// Matches conversational filler around a star query, such as a leading
/// `show me all the` or a trailing `i have?`, so `show me all 3 star weapons`
/// searches for `weapons`.
static SEARCH_FILLER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:show me(?:\s+|$))?(?:all(?:\s+the)?(?:\s+|$))?|\s+i have[?.!]*$").unwrap()
});
/// Matches bobblehead names, with or without the `Vault-Tec` prefix.
static BOBBLEHEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:vault[- ]tec\s+)?bobblehead\s*:").unwrap());
/// Matches the names of recognized magazine series.
static MAGAZINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(astoundingly awesome tales|backwoodsman|grognak the barbarian|guns and bullets|live & love|scouts[’'] life|tales from the west virginia hills|tesla science|tumblers today|u\.s\. covert operations manual|unstoppables)\b").unwrap()
});

/// Which storage location quantities are counted from.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Location {
    /// Carried and stashed quantities combined.
    #[default]
    Both,
    /// Carried quantities only.
    Inventory,
    /// Stashed quantities only.
    Stash,
}

impl Location {
    /// Returns the lowercase name shown in the UI and used in saved views.
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Inventory => "inventory",
            Self::Stash => "stash",
        }
    }

    /// Returns the next location in the cycle Both → Inventory → Stash.
    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Inventory,
            Self::Inventory => Self::Stash,
            Self::Stash => Self::Both,
        }
    }

    /// Returns the quantity of `holding` in this location; `Both` saturates.
    pub fn count(self, holding: Holding) -> u64 {
        match self {
            Self::Both => holding.inventory.saturating_add(holding.stash),
            Self::Inventory => holding.inventory,
            Self::Stash => holding.stash,
        }
    }

    /// Returns the export column keys for this location.
    pub(super) fn locations(self) -> &'static [&'static str] {
        match self {
            Self::Both => &["inventory", "stash"],
            Self::Inventory => &["inventory"],
            Self::Stash => &["stash"],
        }
    }
}

/// Item order within each category.
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
pub enum Sort {
    /// Name, A to Z.
    #[default]
    Name,
    /// Name, Z to A.
    ReverseName,
    /// Filtered quantity, highest first, then name.
    Quantity,
    /// Filtered quantity, lowest first, then name.
    ReverseQuantity,
    /// Quantity held by [`Query::sort_character`], highest first, then name.
    /// Without a sort character this is name order.
    Character,
}

impl Sort {
    /// Returns the label shown in the UI.
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "name A–Z",
            Self::ReverseName => "name Z–A",
            Self::Quantity => "quantity high",
            Self::ReverseQuantity => "quantity low",
            Self::Character => "character quantity",
        }
    }

    /// Returns the next sort order in the UI's cycle.
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::ReverseName,
            Self::ReverseName => Self::Quantity,
            Self::Quantity => Self::ReverseQuantity,
            Self::ReverseQuantity => Self::Character,
            Self::Character => Self::Name,
        }
    }
}

/// Everything that decides which items are shown and in what order.
///
/// Sent by the GUI with every view and export request and persisted by the
/// TUI; missing fields fall back to their defaults.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    /// Free-text search over names and legendary effects, with optional star filter.
    pub query: String,
    /// Restricts quantities to one character; `None` counts every character.
    pub character: Option<String>,
    /// [`CATEGORIES`] indices excluded from the results.
    pub hidden: BTreeSet<usize>,
    /// Storage location quantities are counted from.
    pub location: Location,
    /// Keeps only items that at least two characters hold in the location.
    pub shared: bool,
    /// Keeps only legendary items.
    pub legendary: bool,
    /// Order of items within each category.
    pub sort: Sort,
    /// Character whose quantity drives [`Sort::Character`].
    pub sort_character: Option<String>,
}

/// A parsed [`Query::query`].
struct Search {
    /// Lowercase substring to find, with any star filter and filler removed.
    text: String,
    /// Exact star count to require, if the query named one.
    stars: Option<u64>,
}

impl Search {
    /// Lowercases and trims `query`, then extracts the first star filter.
    ///
    /// Filler words are only stripped when a star filter is present, so a
    /// plain search for `all` still matches literally.
    fn parse(query: &str) -> Self {
        let text = query.trim().to_lowercase();
        let Some(captures) = STARS.captures(&text) else {
            return Self { text, stars: None };
        };
        let stars = captures
            .iter()
            .skip(1)
            .flatten()
            .find_map(|value| value.as_str().parse().ok());
        let text = STARS
            .replace(&text, " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let text = SEARCH_FILLER.replace_all(&text, "").trim().to_owned();
        Self { text, stars }
    }

    /// Returns whether `row` has the required stars and its name or any
    /// effect contains the search text. An empty text matches everything.
    fn matches(&self, row: &ItemRow) -> bool {
        self.stars.is_none_or(|stars| row.stars == Some(stars))
            && (self.text.is_empty()
                || std::iter::once(&row.name)
                    .chain(&row.effects)
                    .any(|text| text.to_lowercase().contains(&self.text)))
    }
}

/// Returns the [`CATEGORIES`] index for an item type, ignoring the
/// name-based Bobbleheads and Magazines categories.
pub fn type_index(kind: ItemType) -> usize {
    match kind {
        ItemType::Weapon => 0,
        ItemType::Armor => 1,
        ItemType::Apparel => 2,
        ItemType::FoodWater => 3,
        ItemType::Aid => 4,
        ItemType::Misc => 7,
        ItemType::Holo => 8,
        ItemType::Notes => 9,
        ItemType::Junk => 10,
        ItemType::Mods => 11,
        ItemType::Ammo => 12,
        ItemType::Other => 13,
    }
}

/// Returns the [`CATEGORIES`] index for `row`.
///
/// Aid, notes, misc, and uncategorized items whose names match
/// [`BOBBLEHEAD`] or [`MAGAZINE`] move to those categories.
fn category(row: &ItemRow) -> usize {
    if matches!(
        row.item_type,
        ItemType::Aid | ItemType::Notes | ItemType::Misc | ItemType::Other
    ) {
        let name = row.name.to_lowercase();
        if BOBBLEHEAD.is_match(&name) {
            return 5;
        }
        if MAGAZINE.is_match(&name) {
            return 6;
        }
    }
    type_index(row.item_type)
}

/// The matching items of one category, in display order.
pub struct Group {
    /// [`CATEGORIES`] index.
    pub category: usize,
    /// Saturating sum of [`Query::total`] over the items.
    pub quantity: u64,
    /// Indices into [`Comparison::items`].
    pub items: Vec<usize>,
}

impl Query {
    /// Returns the names of the characters the query covers, in data order.
    pub fn names<'a>(&self, data: &'a Comparison) -> Vec<&'a str> {
        data.characters
            .iter()
            .filter(|c| {
                self.character
                    .as_ref()
                    .is_none_or(|selected| selected == &c.name)
            })
            .map(|c| c.name.as_str())
            .collect()
    }

    /// Returns how many of `row` the character `name` holds in the query's location.
    pub fn holding(&self, row: &ItemRow, name: &str) -> u64 {
        self.location
            .count(row.holdings.get(name).copied().unwrap_or_default())
    }

    /// Returns the quantity of `row` under the query's character and
    /// location filters, saturating.
    pub fn total(&self, row: &ItemRow) -> u64 {
        if let Some(name) = &self.character {
            self.holding(row, name)
        } else {
            row.holdings
                .values()
                .copied()
                .map(|holding| self.location.count(holding))
                .fold(0, u64::saturating_add)
        }
    }

    /// Applies the query to `data` and returns the non-empty groups in
    /// [`CATEGORIES`] order.
    ///
    /// An item is kept when it passes the legendary, search, and shared
    /// filters, has a nonzero filtered total, and its category is not hidden.
    pub fn groups(&self, data: &Comparison) -> Vec<Group> {
        let query = Search::parse(&self.query);
        let mut groups = vec![Vec::new(); CATEGORIES.len()];
        for (index, row) in data.items.iter().enumerate() {
            if (self.legendary && !row.legendary)
                || !query.matches(row)
                || self.total(row) == 0
                || (self.shared
                    && row
                        .holdings
                        .values()
                        .copied()
                        .filter(|holding| self.location.count(*holding) > 0)
                        .take(2)
                        .count()
                        < 2)
            {
                continue;
            }
            let category = category(row);
            if !self.hidden.contains(&category) {
                groups[category].push(index);
            }
        }

        let mut results = Vec::new();
        for (category, mut group) in groups.into_iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            if matches!(self.sort, Sort::ReverseName) {
                group.sort_by_cached_key(|index| {
                    std::cmp::Reverse(data.items[*index].name.to_lowercase())
                });
            } else {
                group.sort_by_cached_key(|index| {
                    let item = &data.items[*index];
                    let order = match self.sort {
                        Sort::Quantity => u64::MAX - self.total(item),
                        Sort::ReverseQuantity => self.total(item),
                        Sort::Character => {
                            u64::MAX
                                - self
                                    .sort_character
                                    .as_deref()
                                    .map_or(0, |name| self.holding(item, name))
                        }
                        Sort::Name | Sort::ReverseName => 0,
                    };
                    (order, item.name.to_lowercase())
                });
            }
            results.push(Group {
                category,
                quantity: group
                    .iter()
                    .map(|index| self.total(&data.items[*index]))
                    .fold(0, u64::saturating_add),
                items: group,
            });
        }
        results
    }
}

/// Unit tests for the shared query rules.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::export::ExportFormat;
    use serde_json::{json, Value};

    /// Guards that filtering, grouping, and every export format agree.
    #[test]
    fn filters_and_exports_the_same_items_in_all_formats() {
        let mut row = ItemRow {
            wiki_page: None,
            name: "=Legendary rifle".into(),
            item_type: ItemType::Weapon,
            legendary: true,
            stars: Some(3),
            item_level: Some(45),
            effects: vec!["Explosive".into()],
            holdings: [
                (
                    "First".into(),
                    Holding {
                        inventory: 2,
                        stash: 3,
                    },
                ),
                (
                    "Second".into(),
                    Holding {
                        inventory: 0,
                        stash: 1,
                    },
                ),
            ]
            .into(),
            total: 6,
        };
        let mut data = Comparison {
            characters: ["First", "Second"]
                .into_iter()
                .map(|name| crate::inventory::model::CharacterSummary {
                    record_id: None,
                    name: name.into(),
                    level: None,
                    file: String::new(),
                    updated_unix_ms: None,
                    managed: false,
                })
                .collect(),
            items: vec![],
            warnings: vec![],
        };
        data.items.push(row.clone());
        row.stars = Some(2);
        data.items.push(row);
        let mut view = Query {
            query: "show me all the 3-star explosive I have".into(),
            location: Location::Stash,
            character: Some("First".into()),
            shared: true,
            ..Query::default()
        };
        let groups = view.groups(&data);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].category, 0);
        assert_eq!(groups[0].quantity, 3);
        assert_eq!(groups[0].items, vec![0]);
        let matches = [(0, 0)];
        let csv = view.export(&data, &matches, ExportFormat::Csv).unwrap();
        assert!(csv.contains("\"'=Legendary rifle\""));
        assert!(csv.contains("First (stash)"));
        assert!(!csv.contains("Second (stash)"));
        let json: Value =
            serde_json::from_str(&view.export(&data, &matches, ExportFormat::Json).unwrap())
                .unwrap();
        assert_eq!(
            json["items"][0]["holdings"][0],
            json!({ "character": "First", "quantity": 3, "stash": 3 })
        );
        let txt = view.export(&data, &matches, ExportFormat::Txt).unwrap();
        assert!(txt.contains("=Legendary rifle (3★ · Lv 45) — 3 total\r\n"));
        assert!(txt.contains("First: 3 stash"));
        assert!(!txt.contains("Second:"));
        view.location = Location::Inventory;
        assert!(view.groups(&data).is_empty());

        view.location = Location::Stash;
        view.query = "all stars:3".into();
        assert_eq!(view.groups(&data)[0].items, vec![0]);
        data.items[0].item_type = ItemType::Aid;
        data.items[0].name = "Vault-Tec Bobblehead: Strength".into();
        assert_eq!(CATEGORIES[view.groups(&data)[0].category].1, "Bobbleheads");
        data.items[0].name = "Tesla Science 1".into();
        assert_eq!(CATEGORIES[view.groups(&data)[0].category].1, "Magazines");
    }
}
