//! Port of `ItemTypes.as` from Invent-O-Matic-Stash: maps the game's `filterFlag`
//! bitmask to a coarse item category.

use serde::{Deserialize, Serialize};

/// Coarse item category derived from the dump's `filterFlag`.
///
/// Serialized in `SCREAMING_SNAKE_CASE`, for example `FOOD_WATER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ItemType {
    /// Weapons (flag bit `4`).
    Weapon,
    /// Armor (flag bit `8`).
    Armor,
    /// Apparel (flag bit `16`).
    Apparel,
    /// Food and water (flag bit `32`).
    FoodWater,
    /// Aid (flag bit `64`).
    Aid,
    /// Notes and plans (flag bits `1024` or `2048`).
    Notes,
    /// Miscellaneous items (flag bits `4096` or `8192`).
    Misc,
    /// Mods (flag bit `32768`).
    Mods,
    /// Ammunition (flag bit `65536`).
    Ammo,
    /// Holotapes (flag bit `131072`).
    Holo,
    /// Junk (flag bits `16384` or `262144`).
    Junk,
    /// Anything whose flag matches no known category.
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
    /// Maps a `filterFlag` bitmask to its category.
    ///
    /// The first entry of `FLAG_TABLE` whose mask intersects `flag` wins;
    /// unknown or zero flags map to [`ItemType::Other`].
    pub fn from_filter_flag(flag: u64) -> Self {
        FLAG_TABLE
            .iter()
            .find(|(_, mask)| flag & mask != 0)
            .map_or(ItemType::Other, |(item_type, _)| *item_type)
    }
}

/// Unit tests for `filterFlag` mapping.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the mapping of representative single-bit flags (weapon, notes,
    /// junk, ammo).
    #[test]
    fn maps_single_flags() {
        assert_eq!(ItemType::from_filter_flag(4), ItemType::Weapon);
        assert_eq!(ItemType::from_filter_flag(2048), ItemType::Notes);
        assert_eq!(ItemType::from_filter_flag(262144), ItemType::Junk);
        assert_eq!(ItemType::from_filter_flag(65536), ItemType::Ammo);
    }

    /// Guards table-order precedence when several category bits are set.
    #[test]
    fn first_match_wins_when_multiple_bits_set() {
        assert_eq!(ItemType::from_filter_flag(4 | 16384), ItemType::Weapon);
    }

    /// Guards the `Other` fallback for zero and unrecognized bits.
    #[test]
    fn unknown_flags_are_other() {
        assert_eq!(ItemType::from_filter_flag(0), ItemType::Other);
        assert_eq!(ItemType::from_filter_flag(1 << 30), ItemType::Other);
    }
}
