use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::inventory::model::{Comparison, Holding, ItemRow};
use crate::inventory::types::ItemType;

pub const CATEGORIES: &[&str] = &[
    "Weapon",
    "Armor",
    "Apparel",
    "Food & water",
    "Aid",
    "Bobbleheads",
    "Magazines",
    "Misc",
    "Holotapes",
    "Notes & plans",
    "Junk",
    "Mods",
    "Ammo",
    "Other",
];

static STARS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bstars?:\s*([1-5])\b|\b([1-5])(?:\s*[-–]\s*|\s+)stars?\b|\b([1-5])\s*★").unwrap()
});
static SEARCH_FILLER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:show me\s+)?(?:all(?:\s+the)?\s+)?|\s+i have[?.!]*$").unwrap()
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

    fn locations(self) -> &'static [&'static str] {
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
pub struct View {
    pub query: String,
    pub character: Option<String>,
    pub hidden: BTreeSet<usize>,
    pub collapsed: BTreeSet<usize>,
    pub location: Location,
    pub shared: bool,
    pub legendary: bool,
    pub sort: Sort,
    pub sort_character: Option<String>,
    pub characters_tab: bool,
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

pub enum Row {
    Group {
        category: usize,
        quantity: u64,
        count: usize,
    },
    Item(usize),
}

#[derive(Clone, Copy)]
pub enum ExportFormat {
    Csv,
    Json,
    Txt,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Txt => "txt",
        }
    }
}

pub struct Rows {
    pub visible: Vec<Row>,
    pub matches: Vec<(usize, usize)>,
}

impl View {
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

    pub fn rows(&self, data: &Comparison) -> Rows {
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

        let mut visible = Vec::new();
        let mut matches = Vec::new();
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
            visible.push(Row::Group {
                category,
                quantity: group
                    .iter()
                    .map(|index| self.total(&data.items[*index]))
                    .fold(0, u64::saturating_add),
                count: group.len(),
            });
            if !self.collapsed.contains(&category) {
                visible.extend(group.iter().copied().map(Row::Item));
            }
            matches.extend(group.into_iter().map(|index| (category, index)));
        }
        Rows { visible, matches }
    }

    pub fn export(
        &self,
        data: &Comparison,
        matches: &[(usize, usize)],
        format: ExportFormat,
    ) -> Result<String, String> {
        let names = self.names(data);
        if matches!(format, ExportFormat::Txt) {
            return Ok(self.export_text(data, matches, &names));
        }
        if matches!(format, ExportFormat::Json) {
            let items = matches.iter().map(|&(category, index)| {
                let item = &data.items[index];
                let holdings = names.iter().map(|name| {
                    let holding = item.holdings.get(*name).copied().unwrap_or_default();
                    let mut value = json!({ "character": name, "quantity": self.location.count(holding) });
                    for &location in self.location.locations() {
                        value[location] = json!(if location == "inventory" { holding.inventory } else { holding.stash });
                    }
                    value
                }).collect::<Vec<Value>>();
                json!({
                    "name": item.name, "type": CATEGORIES[type_index(item.item_type)], "category": CATEGORIES[category],
                    "legendary": item.legendary, "stars": item.stars, "itemLevel": item.item_level,
                    "effects": item.effects, "total": self.total(item), "holdings": holdings,
                })
            }).collect::<Vec<_>>();
            return serde_json::to_string_pretty(
                &json!({ "location": self.location, "items": items }),
            )
            .map(|text| text + "\n")
            .map_err(|err| err.to_string());
        }

        let locations = self.location.locations();
        let mut headings = [
            "Item",
            "Category",
            "Type",
            "Legendary",
            "Stars",
            "Item level",
            "Effects",
            "Total",
        ]
        .map(csv_cell)
        .to_vec();
        headings.extend(names.iter().flat_map(|name| {
            locations
                .iter()
                .map(move |location| csv_cell(&format!("{name} ({location})")))
        }));
        let mut output = headings.join(",") + "\r\n";
        for &(category, index) in matches {
            let row = &data.items[index];
            let mut cells = vec![
                csv_cell(&row.name),
                csv_cell(CATEGORIES[category]),
                csv_cell(CATEGORIES[type_index(row.item_type)]),
                row.legendary.to_string(),
                row.stars.map_or_else(String::new, |n| n.to_string()),
                row.item_level.map_or_else(String::new, |n| n.to_string()),
                csv_cell(&row.effects.join("\n")),
                self.total(row).to_string(),
            ];
            for name in &names {
                let holding = row.holdings.get(*name).copied().unwrap_or_default();
                cells.extend(locations.iter().map(|location| {
                    if *location == "inventory" {
                        holding.inventory
                    } else {
                        holding.stash
                    }
                    .to_string()
                }));
            }
            output.push_str(&cells.join(","));
            output.push_str("\r\n");
        }
        Ok(output)
    }

    fn export_text(&self, data: &Comparison, matches: &[(usize, usize)], names: &[&str]) -> String {
        let mut lines = vec![format!(
            "B for Item Search · {} · {} {}",
            self.location.label(),
            matches.len(),
            if matches.len() == 1 { "row" } else { "rows" }
        )];
        let mut previous = None;
        for &(category, index) in matches {
            if previous != Some(category) {
                previous = Some(category);
                lines.extend([String::new(), CATEGORIES[category].into()]);
            }
            let item = &data.items[index];
            let meta = [
                item.stars
                    .filter(|stars| *stars > 0)
                    .map(|stars| format!("{stars}★")),
                item.item_level.map(|level| format!("Lv {level}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let label = if meta.is_empty() {
                text_line(&item.name)
            } else {
                format!("{} ({meta})", text_line(&item.name))
            };
            lines.push(format!("  {label} — {} total", self.total(item)));
            lines.extend(
                item.effects
                    .iter()
                    .map(|effect| format!("    • {}", text_line(effect))),
            );
            lines.extend(names.iter().map(|name| {
                let holding = item.holdings.get(*name).copied().unwrap_or_default();
                let counts = self
                    .location
                    .locations()
                    .iter()
                    .map(|location| {
                        let count = if *location == "inventory" {
                            holding.inventory
                        } else {
                            holding.stash
                        };
                        format!("{count} {location}")
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                format!("    {}: {counts}", text_line(name))
            }));
        }
        lines.join("\r\n") + "\r\n"
    }
}

fn text_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

fn csv_cell(value: &str) -> String {
    let trimmed = value.trim_start_matches(|ch: char| ch.is_whitespace() || ch.is_control());
    let prefix =
        if trimmed.starts_with(['=', '+', '@', '-']) || value.starts_with(['\t', '\r', '\n']) {
            "'"
        } else {
            ""
        };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_exports_the_same_items_even_if_the_group_is_collapsed() {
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
        let mut view = View {
            query: "show me all the 3-star explosive I have".into(),
            location: Location::Stash,
            character: Some("First".into()),
            shared: true,
            collapsed: [0].into(),
            ..View::default()
        };
        let rows = view.rows(&data);
        assert_eq!(rows.matches, vec![(0, 0)]);
        assert!(matches!(
            rows.visible.as_slice(),
            [Row::Group {
                count: 1,
                quantity: 3,
                ..
            }]
        ));
        let csv = view
            .export(&data, &rows.matches, ExportFormat::Csv)
            .unwrap();
        assert!(csv.contains("\"'=Legendary rifle\""));
        assert!(csv.contains("First (stash)"));
        assert!(!csv.contains("Second (stash)"));
        let json: Value = serde_json::from_str(
            &view
                .export(&data, &rows.matches, ExportFormat::Json)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            json["items"][0]["holdings"][0],
            json!({ "character": "First", "quantity": 3, "stash": 3 })
        );
        let txt = view
            .export(&data, &rows.matches, ExportFormat::Txt)
            .unwrap();
        assert!(txt.contains("=Legendary rifle (3★ · Lv 45) — 3 total\r\n"));
        assert!(txt.contains("First: 3 stash"));
        assert!(!txt.contains("Second:"));
        view.location = Location::Inventory;
        assert!(view.rows(&data).matches.is_empty());
    }
}
