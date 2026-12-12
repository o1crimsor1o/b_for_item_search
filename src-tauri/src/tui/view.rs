//! Persisted terminal view state and the visible row list derived from it.
//!
//! The view's on-disk JSON format predates this module and must stay
//! readable: the shared [`Query`] fields are flattened into the top level.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::inventory::{model::Comparison, view::Query};

/// Terminal view preferences saved between sessions.
///
/// Missing fields fall back to their defaults so older or partial files load.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    /// Search text, filters, and sort order, using the rules shared with the GUI.
    #[serde(flatten)]
    pub rules: Query,
    /// Category indices whose item rows are hidden.
    pub collapsed: BTreeSet<usize>,
    /// Whether the Characters tab, rather than Inventory, is selected.
    pub characters_tab: bool,
}

/// One line of the Inventory table.
pub enum Row {
    /// A category header summarizing its matching items.
    Group {
        /// Index into the shared category catalog.
        category: usize,
        /// Saturating sum of the matching items' quantities under the query's
        /// character and location filters.
        quantity: u64,
        /// Number of distinct matching item rows.
        count: usize,
    },
    /// An item row, holding its index into [`Comparison::items`].
    Item(usize),
}

/// Rows produced by [`View::rows`].
pub struct Rows {
    /// Rows to draw, with collapsed categories reduced to their header.
    pub visible: Vec<Row>,
    /// Every matching item as `(category, item_index)`, including items in
    /// collapsed categories, for the match count and export.
    pub matches: Vec<(usize, usize)>,
}

impl View {
    /// Applies the view's query to `data` and lays out the table rows in
    /// category order.
    pub fn rows(&self, data: &Comparison) -> Rows {
        let mut visible = Vec::new();
        let mut matches = Vec::new();
        for group in self.rules.groups(data) {
            visible.push(Row::Group {
                category: group.category,
                quantity: group.quantity,
                count: group.items.len(),
            });
            if !self.collapsed.contains(&group.category) {
                visible.extend(group.items.iter().copied().map(Row::Item));
            }
            matches.extend(group.items.into_iter().map(|index| (group.category, index)));
        }
        Rows { visible, matches }
    }
}

/// Unit tests for terminal view persistence.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards backward compatibility with the existing saved view format.
    #[test]
    fn reads_existing_view_preferences() {
        let view: View = serde_json::from_str(
            r#"{"query":"stars:3","location":"stash","sort":"ReverseName","collapsed":[2],"characters_tab":true}"#,
        )
        .unwrap();
        assert_eq!(view.rules.query, "stars:3");
        assert_eq!(view.rules.location.label(), "stash");
        assert!(view.collapsed.contains(&2));
        assert!(view.characters_tab);
        let saved = serde_json::to_value(view).unwrap();
        assert_eq!(saved["sort"], "ReverseName");
        assert_eq!(saved["query"], "stars:3");
    }
}
