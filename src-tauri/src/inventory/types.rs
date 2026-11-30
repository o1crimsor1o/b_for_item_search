//! Port of `ItemTypes.as` from Invent-O-Matic-Stash: maps the game's `filterFlag`
//! bitmask to a coarse item category.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ItemType {
    Weapon,
    Armor,
    Apparel,
    FoodWater,
    Aid,
    Notes,
    Misc,
    Mods,
    Ammo,
    Holo,
    Junk,
    Other,
}

/// Checked in order; an item matching several categories takes the first.
const FLAG_TABLE: &[(ItemType, u64)] = &[
    (ItemType::Weapon, 4),
    (ItemType::Armor, 8),
    (ItemType::Apparel, 16),
    (ItemType::FoodWater, 32),
    (ItemType::Aid, 64),
    (ItemType::Notes, 1024 | 2048),
    (ItemType::Misc, 4096 | 8192),
    (ItemType::Mods, 32768),
    (ItemType::Ammo, 65536),
    (ItemType::Holo, 131072),
    (ItemType::Junk, 16384 | 262144),
];

impl ItemType {
    pub fn from_filter_flag(flag: u64) -> Self {
        FLAG_TABLE
            .iter()
            .find(|(_, mask)| flag & mask != 0)
            .map_or(ItemType::Other, |(item_type, _)| *item_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_single_flags() {
        assert_eq!(ItemType::from_filter_flag(4), ItemType::Weapon);
        assert_eq!(ItemType::from_filter_flag(2048), ItemType::Notes);
        assert_eq!(ItemType::from_filter_flag(262144), ItemType::Junk);
        assert_eq!(ItemType::from_filter_flag(65536), ItemType::Ammo);
    }

    #[test]
    fn first_match_wins_when_multiple_bits_set() {
        assert_eq!(ItemType::from_filter_flag(4 | 16384), ItemType::Weapon);
    }

    #[test]
    fn unknown_flags_are_other() {
        assert_eq!(ItemType::from_filter_flag(0), ItemType::Other);
        assert_eq!(ItemType::from_filter_flag(1 << 30), ItemType::Other);
    }
}
