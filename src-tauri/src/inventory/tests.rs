//! Unit tests for folder scanning and comparison building.
//!
//! Most tests write synthetic dumps into a temporary folder, with explicit
//! modification times where ordering matters.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::json;
use tempfile::TempDir;

use super::types::ItemType;
use super::*;

/// Writes `body` as JSON to `dir/file` and backdates its modification time by
/// `age_secs`.
fn write_dump(dir: &Path, file: &str, body: &serde_json::Value, age_secs: u64) {
    let path = dir.join(file);
    fs::write(&path, serde_json::to_vec(body).unwrap()).unwrap();
    let mtime = SystemTime::now() - Duration::from_secs(age_secs);
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
}

/// Builds a one-character dump in the shape the mod writes.
fn dump(
    character: &str,
    level: u64,
    inventory: serde_json::Value,
    stash: serde_json::Value,
) -> serde_json::Value {
    json!({
        "modName": "Invent-O-Matic-Extractor",
        "version": 1.0,
        "characterInventories": {
            character: {
                "playerInventory": inventory,
                "stashInventory": stash,
                "AccountInfoData": { "name": "account" },
                "CharacterInfoData": { "name": character, "level": level }
            }
        }
    })
}

/// Returns the row named `name`, panicking with the name when it is missing.
fn row<'a>(comparison: &'a Comparison, name: &str) -> &'a ItemRow {
    comparison
        .items
        .iter()
        .find(|row| row.name == name)
        .unwrap_or_else(|| panic!("no row named {name}"))
}

/// Guards per-character inventory and stash totals for a shared item.
#[test]
fn merges_counts_across_characters_and_locations() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "a.json",
        &dump(
            "Alpha",
            50,
            json!([{ "text": "Stimpak", "count": 10, "filterFlag": 64 }]),
            json!([{ "text": "Stimpak", "count": 5, "filterFlag": 64 }]),
        ),
        10,
    );
    write_dump(
        dir.path(),
        "b.json",
        &dump(
            "Bravo",
            20,
            json!([]),
            json!([{ "text": "Stimpak", "count": 3, "filterFlag": 64 }]),
        ),
        10,
    );

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert!(comparison.warnings.is_empty(), "{:?}", comparison.warnings);
    let names: Vec<_> = comparison
        .characters
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(names, ["Alpha", "Bravo"]);
    assert_eq!(comparison.characters[0].level, Some(50));

    let stimpak = row(&comparison, "Stimpak");
    assert_eq!(stimpak.item_type, ItemType::Aid);
    assert_eq!(stimpak.total, 18);
    assert_eq!(
        stimpak.holdings["Alpha"],
        Holding {
            inventory: 10,
            stash: 5
        }
    );
    assert_eq!(
        stimpak.holdings["Bravo"],
        Holding {
            inventory: 0,
            stash: 3
        }
    );
}

/// Guards that the newer of two raw dumps for one character is used.
#[test]
fn newest_dump_wins_for_the_same_character() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "old.json",
        &dump(
            "Alpha",
            10,
            json!([{ "text": "Old Item", "count": 1 }]),
            json!([]),
        ),
        1000,
    );
    write_dump(
        dir.path(),
        "new.json",
        &dump(
            "Alpha",
            11,
            json!([{ "text": "New Item", "count": 1 }]),
            json!([]),
        ),
        10,
    );

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert_eq!(comparison.characters.len(), 1);
    assert_eq!(comparison.characters[0].file, "new.json");
    assert_eq!(comparison.characters[0].level, Some(11));
    let names: Vec<_> = comparison.items.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["New Item"]);
}

/// Guards that different legendary rolls of one item are not merged.
#[test]
fn legendary_rolls_stay_on_separate_rows() {
    let legendary = |stars: u64, desc: &str| {
        json!({
            "text": "Handmade Rifle", "count": 1, "filterFlag": 4, "isLegendary": true,
            "numLegendaryStars": stars, "itemLevel": 50,
            "ItemCardEntries": [{ "text": "DESC", "value": desc }, { "text": "$wt", "value": 9.6 }]
        })
    };
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "a.json",
        &dump(
            "Alpha",
            50,
            json!([
                legendary(3, "Bloodied ¬\nExplosive ¬¬\nBleed Damage §\n"),
                legendary(3, "Bloodied ¬\nExplosive ¬¬\nBleed Damage §\n"),
                legendary(1, "Anti-Armor ¬\n"),
                { "text": "Handmade Rifle", "count": 2, "filterFlag": 4 }
            ]),
            json!([]),
        ),
        10,
    );

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert_eq!(comparison.items.len(), 3);
    let three_star = comparison
        .items
        .iter()
        .find(|r| r.stars == Some(3))
        .unwrap();
    assert_eq!(three_star.total, 2);
    assert_eq!(
        three_star.effects,
        ["Bloodied", "Explosive", "Bleed Damage"]
    );
    assert_eq!(three_star.item_level, Some(50));
    let plain = comparison.items.iter().find(|r| !r.legendary).unwrap();
    assert_eq!(plain.total, 2);
    assert_eq!(plain.stars, None);
    assert!(plain.effects.is_empty());
}

/// Guards conversion of a `¬` name prefix into a star count.
#[test]
fn legendary_mod_star_markers_become_stars() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "a.json",
        &dump(
            "Alpha",
            50,
            json!([{ "text": "¬¬¬¬ Bully's", "count": 2, "filterFlag": 32768, "isLegendary": false, "numLegendaryStars": 0 }]),
            json!([]),
        ),
        10,
    );

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    let bullys = row(&comparison, "Bully's");
    assert!(bullys.legendary);
    assert_eq!(bullys.stars, Some(4));
    assert_eq!(bullys.item_type, ItemType::Mods);
    assert_eq!(bullys.total, 2);
}

/// Guards that JSON in `.ini` files is accepted.
#[test]
fn ini_files_written_by_the_mod_are_loaded() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "itemsmod.INI",
        &dump("Alpha", 1, json!([]), json!([])),
        10,
    );

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert_eq!(comparison.characters.len(), 1);
    assert_eq!(comparison.characters[0].file, "itemsmod.INI");
}

/// Guards lenient parsing of mistyped scalars and malformed entries.
#[test]
fn lenient_field_types_do_not_reject_the_file() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "a.json",
        &json!({
            "characterInventories": {
                "Alpha": {
                    "playerInventory": [
                        { "text": "Purified Water", "count": "7", "filterFlag": 32.0, "isLegendary": 0 },
                        "not an item",
                        { "count": 2 },
                        { "text": "Mystery", "count": -1, "filterFlag": null }
                    ],
                    "stashInventory": "corrupt",
                    "CharacterInfoData": "corrupt"
                }
            }
        }),
        10,
    );

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert!(comparison.warnings.is_empty(), "{:?}", comparison.warnings);
    assert_eq!(comparison.characters[0].level, None);
    let water = row(&comparison, "Purified Water");
    assert_eq!(water.total, 7);
    assert_eq!(water.item_type, ItemType::FoodWater);
    assert_eq!(row(&comparison, UNNAMED_ITEM).total, 2);
    let mystery = row(&comparison, "Mystery");
    assert_eq!(mystery.item_type, ItemType::Other);
    assert_eq!(mystery.total, 1, "unparseable count defaults to 1");
}

/// Guards that malformed or non-dump JSON becomes a warning, other extensions
/// and folders are ignored silently, and valid dumps still load.
#[test]
fn bad_files_become_warnings_and_good_files_still_load() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "good.json",
        &dump("Alpha", 1, json!([]), json!([])),
        10,
    );
    fs::write(dir.path().join("broken.json"), b"{ not json").unwrap();
    fs::write(dir.path().join("other.json"), br#"{"some": "config"}"#).unwrap();
    fs::write(dir.path().join("notes.txt"), b"ignored").unwrap();
    fs::create_dir(dir.path().join("folder.json")).unwrap();

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert_eq!(comparison.characters.len(), 1);
    assert_eq!(comparison.warnings.len(), 2, "{:?}", comparison.warnings);
    assert!(comparison
        .warnings
        .iter()
        .any(|w| w.starts_with("broken.json")));
    assert!(comparison
        .warnings
        .iter()
        .any(|w| w.starts_with("other.json")));
}

/// Guards the per-file size cap.
#[test]
fn oversized_files_are_skipped() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "big.json",
        &dump("Alpha", 1, json!([]), json!([])),
        10,
    );
    let limits = Limits {
        max_file_bytes: 16,
        ..Limits::default()
    };

    let comparison = load_folder(dir.path(), &limits).unwrap();

    assert!(comparison.characters.is_empty());
    assert_eq!(comparison.warnings.len(), 1);
    assert!(comparison.warnings[0].contains("larger than"));
}

/// Guards the file-count cap and that it keeps the newest files.
#[test]
fn file_count_is_capped_keeping_the_newest() {
    let dir = TempDir::new().unwrap();
    write_dump(
        dir.path(),
        "old.json",
        &dump("Old", 1, json!([]), json!([])),
        1000,
    );
    write_dump(
        dir.path(),
        "new.json",
        &dump("New", 1, json!([]), json!([])),
        10,
    );
    let limits = Limits {
        max_files: 1,
        ..Limits::default()
    };

    let comparison = load_folder(dir.path(), &limits).unwrap();

    assert_eq!(comparison.characters.len(), 1);
    assert_eq!(comparison.characters[0].name, "New");
    assert_eq!(comparison.warnings.len(), 1);
}

/// Guards that symlinked dumps are skipped with a warning.
#[cfg(unix)]
#[test]
fn symlinks_are_not_followed() {
    let outside = TempDir::new().unwrap();
    write_dump(
        outside.path(),
        "secret.json",
        &dump("Outside", 1, json!([]), json!([])),
        10,
    );
    let dir = TempDir::new().unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("secret.json"),
        dir.path().join("link.json"),
    )
    .unwrap();

    let comparison = load_folder(dir.path(), &Limits::default()).unwrap();

    assert!(comparison.characters.is_empty());
    assert_eq!(comparison.warnings.len(), 1);
    assert!(comparison.warnings[0].starts_with("link.json"));
}

/// Guards that an unlistable folder is an error rather than an empty result.
#[test]
fn missing_folder_is_an_error() {
    let dir = TempDir::new().unwrap();
    assert!(load_folder(&dir.path().join("nope"), &Limits::default()).is_err());
}

/// Smoke test against real dumps in the git-ignored `dumps/` folder:
/// `cargo test -- --ignored --nocapture real_dumps`
#[test]
#[ignore = "needs real dumps in ../dumps"]
fn real_dumps_load_cleanly() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../dumps");
    let comparison = load_folder(&dir, &Limits::default()).unwrap();

    println!("warnings: {:?}", comparison.warnings);
    for character in &comparison.characters {
        println!(
            "character: level {:?}, file {}",
            character.level, character.file
        );
    }
    let legendary = comparison.items.iter().filter(|r| r.legendary).count();
    let total: u64 = comparison.items.iter().map(|r| r.total).sum();
    println!(
        "rows: {} ({legendary} legendary), total count {total}",
        comparison.items.len()
    );
    if let Some(row) = comparison.items.iter().find(|r| r.stars == Some(3)) {
        println!("3-star example effects: {:?}", row.effects);
    }
    let mut by_type = BTreeMap::new();
    for row in &comparison.items {
        *by_type.entry(format!("{:?}", row.item_type)).or_insert(0) += 1;
    }
    println!("rows by type: {by_type:?}");
    assert!(comparison.warnings.is_empty());
    assert!(!comparison.characters.is_empty());
}
