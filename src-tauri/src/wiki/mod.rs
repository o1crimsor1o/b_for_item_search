//! Fallout Wiki links for catalogued items.
//!
//! Item names resolve to page IDs only through the bundled, hand-verified
//! `rules-v1.json` catalog, and only `https://fallout.fandom.com/wiki/` URLs
//! built from its titles are ever opened. No inventory data leaves the app.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::inventory::types::ItemType;

/// Page IDs keyed by category (`WEAPON`, `AMMO`, ...) and lowercase item name.
type Categories = BTreeMap<String, BTreeMap<String, u32>>;

/// The bundled catalog's shape.
#[derive(Deserialize)]
struct Catalog {
    /// Canonical item names per category.
    pages: Categories,
    /// Alternate in-game spellings, checked before `pages`.
    overrides: Categories,
    /// Article title for each page ID, used to build the URL.
    titles: BTreeMap<u32, String>,
}

/// Returns the bundled catalog, parsing it on first use.
///
/// # Panics
///
/// Panics if the embedded `rules-v1.json` is malformed; the unit tests
/// exercise it, so a bad catalog fails the build's test run first.
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("rules-v1.json")).expect("valid bundled wiki catalog")
    })
}

/// Resolves an item to its catalogued Fallout Wiki page ID.
///
/// Matching is case-insensitive on the trimmed name and limited to weapons,
/// armor, food and water, aid, ammo, and notes. Overrides win over canonical
/// names. A `Plan: X` note resolves to weapon or armor `X`, and `Bulk X` ammo
/// resolves to `X`. Uncatalogued items return `None`.
pub fn page(item_type: ItemType, name: &str) -> Option<u32> {
    let category = match item_type {
        ItemType::Weapon => "WEAPON",
        ItemType::Armor => "ARMOR",
        ItemType::FoodWater => "FOOD_WATER",
        ItemType::Aid => "AID",
        ItemType::Ammo => "AMMO",
        ItemType::Notes => "NOTES",
        _ => return None,
    };
    let name = name.trim().to_lowercase();
    let catalog = catalog();
    if let Some(page) = catalog
        .overrides
        .get(category)
        .and_then(|pages| pages.get(&name))
    {
        return Some(*page);
    }
    if item_type == ItemType::Notes {
        let target = name.strip_prefix("plan: ")?.trim();
        return ["WEAPON", "ARMOR"]
            .iter()
            .find_map(|category| catalog.pages.get(*category)?.get(target).copied());
    }
    let name = if item_type == ItemType::Ammo {
        name.strip_prefix("bulk ").unwrap_or(&name)
    } else {
        &name
    };
    catalog.pages.get(category)?.get(name).copied()
}

/// Builds the percent-encoded article URL for `page`, or `None` when the
/// catalog has no title for it.
fn url(page: u32) -> Option<String> {
    let title = catalog().titles.get(&page)?.replace(' ', "_");
    let slug = percent_encoding::utf8_percent_encode(&title, percent_encoding::NON_ALPHANUMERIC);
    Some(format!("https://fallout.fandom.com/wiki/{slug}"))
}

/// Opens the article for `page` in the default browser.
///
/// # Errors
///
/// Returns a user-facing message when the page is not catalogued or the
/// browser cannot be launched.
pub fn open(page: u32) -> Result<(), String> {
    let url = url(page).ok_or("No verified Fallout Wiki page is available")?;
    open_url(&url)
}

/// Opens `url` with `xdg-open`.
///
/// # Errors
///
/// Returns a user-facing message when `xdg-open` cannot start or fails.
#[cfg(target_os = "linux")]
fn open_url(url: &str) -> Result<(), String> {
    use std::process::Command;

    let status = Command::new("xdg-open")
        .arg(url)
        .status()
        .map_err(|error| format!("Could not open the web browser: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Could not open the web browser".into())
    }
}

/// Opens `url` with `ShellExecuteW`.
///
/// # Errors
///
/// Returns a user-facing message when the shell reports failure (a return
/// value of 32 or less, per the Win32 contract).
#[cfg(windows)]
fn open_url(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |text: &str| {
        text.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err("Could not open the web browser".into())
    }
}

/// Opening links is unsupported on other platforms.
///
/// # Errors
///
/// Always returns an "unavailable" message.
#[cfg(not(any(windows, target_os = "linux")))]
fn open_url(_url: &str) -> Result<(), String> {
    Err("Opening Fallout Wiki links is unavailable on this platform".into())
}

/// Unit tests for catalog lookup and URL building.
#[cfg(test)]
mod tests {
    use super::*;

    /// Guards category scoping, override and prefix rules, and URL encoding.
    #[test]
    fn resolves_only_verified_pages_in_the_matching_category() {
        assert_eq!(page(ItemType::Ammo, "Bulk .308 Round"), Some(578227));
        assert_eq!(page(ItemType::Ammo, "Bulk 5.56mm round"), Some(578233));
        assert_eq!(page(ItemType::Notes, "Plan: The Fixer"), Some(592410));
        assert_eq!(page(ItemType::Misc, "Stimpak"), None);
        assert_eq!(page(ItemType::Notes, "Plan: Unverified name"), None);
        assert!(url(0).is_none());
        assert_eq!(
            url(592410).as_deref(),
            Some("https://fallout.fandom.com/wiki/The%5FFixer")
        );
    }
}
