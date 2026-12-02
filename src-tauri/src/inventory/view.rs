use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::inventory::model::{Comparison, Holding, ItemRow};
use crate::inventory::types::ItemType;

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

static STARS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bstars?:\s*([1-5])\b|\b([1-5])(?:\s*[-–]\s*|\s+)stars?\b|\b([1-5])\s*★").unwrap()
});
static SEARCH_FILLER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:show me(?:\s+|$))?(?:all(?:\s+the)?(?:\s+|$))?|\s+i have[?.!]*$").unwrap()
});
static BOBBLEHEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:vault[- ]tec\s+)?bobblehead\s*:").unwrap());
static MAGAZINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(astoundingly awesome tales|backwoodsman|grognak the barbarian|guns and bullets|live & love|scouts[’'] life|tales from the west virginia hills|tesla science|tumblers today|u\.s\. covert operations manual|unstoppables)\b").unwrap()
});

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Location {
    #[default]
    Both,
    Inventory,
    Stash,
}

impl Location {
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Inventory => "inventory",
            Self::Stash => "stash",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Inventory,
            Self::Inventory => Self::Stash,
            Self::Stash => Self::Both,
        }
    }

    pub fn count(self, holding: Holding) -> u64 {
        match self {
            Self::Both => holding.inventory.saturating_add(holding.stash),
            Self::Inventory => holding.inventory,
            Self::Stash => holding.stash,
        }
    }

    pub(super) fn locations(self) -> &'static [&'static str] {
        match self {
            Self::Both => &["inventory", "stash"],
            Self::Inventory => &["inventory"],
            Self::Stash => &["stash"],
        }
    }
}

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Name,
    ReverseName,
    Quantity,
    ReverseQuantity,
    Character,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "name A–Z",
            Self::ReverseName => "name Z–A",
            Self::Quantity => "quantity high",
            Self::ReverseQuantity => "quantity low",
            Self::Character => "character quantity",
        }
    }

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

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    pub query: String,
    pub character: Option<String>,
    pub hidden: BTreeSet<usize>,
    pub location: Location,
    pub shared: bool,
    pub legendary: bool,
    pub sort: Sort,
    pub sort_character: Option<String>,
}

struct Search {
    text: String,
    stars: Option<u64>,
}

impl Search {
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

    fn matches(&self, row: &ItemRow) -> bool {
        self.stars.is_none_or(|stars| row.stars == Some(stars))
            && (self.text.is_empty()
                || std::iter::once(&row.name)
                    .chain(&row.effects)
                    .any(|text| text.to_lowercase().contains(&self.text)))
    }
}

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

pub struct Group {
    pub category: usize,
    pub quantity: u64,
    pub items: Vec<usize>,
}

impl Query {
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

    pub fn holding(&self, row: &ItemRow, name: &str) -> u64 {
        self.location
            .count(row.holdings.get(name).copied().unwrap_or_default())
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::export::ExportFormat;
    use serde_json::{json, Value};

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
