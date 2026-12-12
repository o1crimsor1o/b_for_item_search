//! CSV, JSON, and TXT export encoding shared by both clients.
//!
//! File selection and writing stay with each client. Every format exports
//! the given matches in order, with per-character quantities for the
//! characters the [`Query`] covers and only the columns of its location.
//! CSV and TXT use CRLF line endings; JSON ends with a single newline.

use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    model::Comparison,
    view::{type_index, Query, CATEGORIES},
};

/// A supported export file format, named in lowercase over IPC.
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    /// Comma-separated values with spreadsheet formula injection neutralized.
    Csv,
    /// Pretty-printed JSON with one object per item.
    Json,
    /// Human-readable text grouped under category headings.
    Txt,
}

impl ExportFormat {
    /// Returns the file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Txt => "txt",
        }
    }
}

impl Query {
    /// Encodes `matches`, a list of `(category, item_index)` pairs, in
    /// `format`.
    ///
    /// Totals use [`Query::total`]; per-character columns show raw inventory
    /// and stash counts for the query's location.
    ///
    /// # Errors
    ///
    /// Returns the serializer's message if JSON encoding fails.
    ///
    /// # Panics
    ///
    /// Panics if a match holds an index outside `data.items` or
    /// [`CATEGORIES`]; callers pass matches produced from the same `data`.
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
                    "name": item.name, "type": CATEGORIES[type_index(item.item_type)].1, "category": CATEGORIES[category].1,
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
                csv_cell(CATEGORIES[category].1),
                csv_cell(CATEGORIES[type_index(row.item_type)].1),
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

    /// Encodes the TXT format: a summary line, then each category heading
    /// followed by its items, effects, and per-character counts.
    ///
    /// # Panics
    ///
    /// Panics on out-of-range indices, as [`Query::export`] does.
    fn export_text(&self, data: &Comparison, matches: &[(usize, usize)], names: &[&str]) -> String {
        let mut lines = vec![format!(
            "B for Brahmin Item Search · {} · {} {}",
            self.location.label(),
            matches.len(),
            if matches.len() == 1 { "row" } else { "rows" }
        )];
        let mut previous = None;
        for &(category, index) in matches {
            if previous != Some(category) {
                previous = Some(category);
                lines.extend([String::new(), CATEGORIES[category].1.into()]);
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

/// Replaces control characters with spaces so dump text cannot break TXT lines.
fn text_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect()
}

/// Quotes `value` as a CSV cell.
///
/// Prefixes `'` when the value, after leading whitespace and control
/// characters, starts with `=`, `+`, `@`, or `-`, or when it starts with a
/// tab or line break, so spreadsheets do not evaluate dump text as a formula.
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
