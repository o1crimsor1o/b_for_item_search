# Changelog

## 0.10.1

- Upgrade Tauri and the checksum and lockfile dependencies. Use the desktop portal for Linux file dialogs.
- Align the declared Rust version with the pinned build toolchain.

## 0.10.0

- Give the two-headed brahmin room to walk back and forth in the header, with quicker steps during Refresh and a motion toggle in F1 Help.

## 0.9.0

- Show the Steam dump candidate, the path Refresh used, or the remembered manual source.
- Search by exact star count, select a single category quickly, and expand or collapse every matching section.
- Export filtered inventory to CSV or JSON. Import the CSV into Google Sheets for a spreadsheet view.

## 0.8.0

- Rename the app to B for Item Search and the executable and man page to `b-for-item-search`.

- Refocus B for Item Search on viewing inventories and importing dumps. Remove the Better Inventory, Improved Pipboy Stats, and Improved Workbench configuration editors. Existing mod configuration files and timestamped backups stay in place.
- Reject imports that would overwrite an existing file that does not contain a character dump.

## 0.7.0

- Add the Improved Workbench editor, including crafting rules, repair, legendary mod tracking, perk cards, and layout.
- Preserve nested configuration values and craft-rule order when applying changes.

## 0.6.0

- Edit Improved Pipboy Stats hotkeys, heading text, hide lists, and perk and curve-table mappings.
- Preserve configuration comments and formatting outside edited values.

## 0.5.0

- Add a Better Inventory editor with JSON preview, external-change detection, and timestamped backups.

## 0.4.0

- Open verified Fallout Wiki item pages from an offline catalog.
- Update the README to describe the app’s current scope.

## 0.3.0

- Add Inventory and Characters tabs with saved filters, collapsible categories, and quantity totals.
- Show snapshot status and import times in the Characters tab.

## 0.2.0

- Import Invent-O-Matic dumps on Refresh with Steam discovery and a native file picker.
- Validate imports and confirm conflicting or empty replacements.
- Add synthetic inventory fixtures and pin the Rust toolchain.
