use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

use crate::inventory::types::ItemType;

type Categories = BTreeMap<String, BTreeMap<String, u32>>;

#[derive(Deserialize)]
struct Catalog {
    pages: Categories,
    overrides: Categories,
    titles: BTreeMap<u32, String>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("rules-v1.json")).expect("valid bundled wiki catalog")
    })
}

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

fn url(page: u32) -> Option<String> {
    let title = catalog().titles.get(&page)?.replace(' ', "_");
    let slug = percent_encoding::utf8_percent_encode(&title, percent_encoding::NON_ALPHANUMERIC);
    Some(format!("https://fallout.fandom.com/wiki/{slug}"))
}

pub fn open(page: u32) -> Result<(), String> {
    let url = url(page).ok_or("No verified Fallout Wiki page is available")?;
    open_url(&url)
}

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

#[cfg(not(any(windows, target_os = "linux")))]
fn open_url(_url: &str) -> Result<(), String> {
    Err("Opening Fallout Wiki links is unavailable on this platform".into())
}

#[cfg(test)]
mod tests {
    use super::*;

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
