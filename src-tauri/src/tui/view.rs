use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::inventory::{model::Comparison, view::Query};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    #[serde(flatten)]
    pub rules: Query,
    pub collapsed: BTreeSet<usize>,
    pub characters_tab: bool,
}

pub enum Row {
    Group {
        category: usize,
        quantity: u64,
        count: usize,
    },
    Item(usize),
}

pub struct Rows {
    pub visible: Vec<Row>,
    pub matches: Vec<(usize, usize)>,
}

impl View {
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

#[cfg(test)]
mod tests {
    use super::*;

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
