# Changelog

## Unreleased

- The Arch recipe clones over HTTPS, so building from GitHub no longer needs an SSH key.

## 0.11.1

- Text pasted into a terminal prompt is limited to 16 KiB, the same as typed text. Before, pasted non-ASCII text could be up to four times longer.

- Every Rust module, function, type and test, and every function in the desktop script, now carries documentation. `make lint` fails when any is missing. The README, man page and F1 help list `Ctrl+R`, the Legendary only filter, sorting by a character's quantity, and where thumbnails and the diagnostic log are kept.

- `make deb`, `make rpm` and `make aur` build Debian, Fedora and Arch packages of the committed checkout into `dist/`. The Debian and Fedora package versions now match the app, the Debian package is in the `utils` section, and `man b-for-item-search-gui` and `man b-for-item-search-tui` open the manual.

- The app-menu, Start menu and installer icons use the shared Brahmin family badge with a magnifier in the corner, and the README opens with the family banner.

- The app is now called B for Brahmin Item Search, matching the rest of the Brahmin family. Windows installers keep their earlier name so existing installs update in place.

- Backup refuses to run when it would leave snapshots out, and names the files it could not include.

- Item Search checks its settings file and folder before reading them.

- Added simpler help for refreshing a character and checking which file the app used.

## 0.11.0

### Desktop and terminal

- Share the Brahmin family look with the bot, mod manager, and downloader: boxes and fields have outlines that stand out at least 3:1 from their background, body text is 15px, and no text is smaller than 12px. The terminal client uses the same pink selection bar, outlined boxes, accent titles, and aubergine background.
- Export filtered results or selected rows as CSV, JSON, or TXT, with the saved path shown after export.
- Make inventory rows easier to scan and mark verified Fallout Wiki links next to item names. Add a desktop detail panel with holdings and optional local Fallout item thumbnails.
- Add a keyboard-driven terminal client for Linux and Windows with search, filters, export, and snapshot management.
- Install `b-for-item-search-gui` and `b-for-item-search-tui` side by side. A shared startup lock allows one interactive client per user profile.
- Preview the auto-detected dump's character, level, and freshness before importing.
- Confirm the snapshot policy: skip unchanged dumps and replace the full saved snapshot on Overwrite.
- Confirm snapshot removal, back up imported snapshots, and restore into a new folder.
- Add About with build, library, memory, and diagnostic reports.
- Animate brahmin in About, empty views, and Refresh feedback. One preference controls all desktop motion.

### Builds and packaging

- Build both Linux executables and both Windows NSIS installers with plain `make`, or select a single client and platform.
- Give the Windows terminal client a separate per-user installer, Start menu entry, and uninstaller.
- Build the Arch package with the system Tauri CLI. Add local Debian and Fedora RPM recipes for both clients.
- Update Ratatui to 0.30.2 and Crossterm to 0.29.0. Resolve the terminal layout cache to `lru` 0.18.5.

### Internals

- Share inventory search, category grouping, quantities, sorting, and CSV/JSON/TXT formatting across the desktop and terminal clients.
- Tie desktop view and export requests to the loaded inventory revision. Discard older view responses when filters change.

### Verification

- Pass lint and shared tests with 36 passing and one real-dump test ignored. Complete the Linux TUI smoke test and produce both Windows installers.
- Leave native Windows runtime, desktop parity, and Debian and Fedora package builds open. See the [verification matrix](plan.md#build-and-verification-status).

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
