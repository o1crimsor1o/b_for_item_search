# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

B for Brahmin Item Search is an inventory viewer and dump importer for Windows and Linux, built with Tauri v2. It reads a folder of Invent-O-Matic-Stash (Fallout 76 mod)
dumps and shows a per-item, per-character comparison of inventory and stash. It holds no history: the newest dump for
each character is all that counts. Branding follows the Brahmin family look defined by the sibling app `b_for_brahmin_bot` (palette, type,
and box rules from its `src/theme.py`, badge from `b_for_brahmin_branding`, whose `tools/build_assets.py` also writes `src-tauri/icons/`). Outline boxes and fields with `--box`;
`--line` is only for rules inside a box.

## Build and package commands

The [verification matrix](plan.md#build-and-verification-status) records completed builds and native checks.

From the repo root, the `Makefile` wraps the common commands:

```bash
make                     # both Linux binaries and both Windows installers
make linux               # both Linux binaries
sudo make install install-tui  # both prebuilt Linux clients under PREFIX
make win                 # both Windows installers via cargo-xwin
make linux-gui          # individual Linux GUI build
make linux-tui          # individual Linux TUI build
make win-gui            # individual Windows GUI installer
make win-tui            # individual Windows TUI installer
make lint test          # formatting, Clippy (including documentation lints), and GUI/TUI-enabled unit tests
```

`packaging/arch/PKGBUILD` (`b-for-item-search-git`) clones `main` over `git+ssh` (the repo is private) and runs:
- `make TAURI_CLI=/usr/bin/cargo-tauri CARGO_ARGS=--frozen linux`
- `cargo test --frozen --features tui`
- `make install install-tui DESTDIR=$pkgdir PREFIX=/usr`

To test unmerged changes, point a temporary copy of the recipe to a local Git snapshot containing the changes. The Debian rules and Fedora RPM spec also call `make linux` and stage both clients. Their native build commands are in the [README](README.md#debian-and-fedora).

The Wayland `app_id` is `b-for-item-search-gui`, which must match `packaging/linux/b-for-item-search-gui.desktop`. If it doesn't, KDE shows a generic "W" window icon instead of the brand icon.

The GUI release uses `cargo tauri build` to embed the frontend and enforce the release CSP. The standalone TUI uses `cargo build --release --no-default-features --features tui --bin b-for-item-search-tui`.

`install` refuses to run when the build is out of date (`make -q build`), so cargo never runs as root. When you change user-visible behaviour, update all three places that describe it: `docs/b-for-item-search.1` (the man page), the F1 help `<dialog>` in `ui/index.html` (the Windows equivalent), and the README.

The raw commands run from `src-tauri/`:

```bash
cargo tauri dev --no-watch                       # run the app (Linux: WebKitGTK 4.1)
cargo test --features tui                        # shared and terminal unit tests
cargo test legendary                             # a single test by name filter
cargo test -- --ignored --nocapture real_dumps   # smoke test against real dumps in ../dumps (git-ignored)
cargo clippy --all-targets --features tui -- -D warnings
cargo fmt --check
cargo tauri build                                # installers for the host OS in target/release/bundle/
cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis   # Windows setup .exe from Linux
```

The Linux→Windows cross-build needs:
- rustup's `x86_64-pc-windows-msvc` target (Arch's `rust` package can't add it)
- `cargo-xwin`, clang and lld
- NSIS built with **x86** stubs and plugins, because Tauri's installer script starts with `Target x86-unicode`. The AUR `nsis` default is amd64-only and fails with `reading stub .../zlib-x86-unicode`.

The `LNK4099` missing-PDB linker warnings are harmless.

No Node toolchain: `ui/` is plain HTML/CSS/JS served as-is (`frontendDist: ../ui`). The CLI comes from
`cargo install tauri-cli --version "~2.13" --locked`.

## Architecture

The Tauri identifier `io.github.o1crimsor1o.inventoryviewer` keeps the existing settings and webview storage paths. The managed snapshot key `_inventoryViewerImport` preserves compatibility with existing dumps.

- `src-tauri/src/inventory/` is pure logic with no Tauri dependency:
  - `model.rs`: serde input/output types. Parsing is deliberately lenient (bad scalars become `None`, bad array entries are dropped).
  - `types.rs`: `filterFlag` bitmask to `ItemType`, ported from the mod's `ItemTypes.as`.
  - `mod.rs`: folder scan, then `build_comparison`. The tests live in `tests.rs`.
- `src-tauri/src/commands.rs`: the explicitly permitted IPC surface.
- `src-tauri/src/settings.rs`: persists the shared folder, manual source, and logging preference in the app config directory.
- `src-tauri/src/workflow.rs` and `snapshots.rs`: shared source selection, refresh, snapshot removal, backup, and restore.
- `src-tauri/src/tui/`: Ratatui comparison, Crossterm input and rendering, and a separate persisted terminal view. The `tui` feature builds without the default desktop feature or a webview.
- `src-tauri/src/inventory/view.rs`: shared exact-star search, categories, inventory/stash quantities, filters, and sorting.
- `src-tauri/src/inventory/export.rs`: shared CSV, JSON, and TXT encoding. The GUI selects destinations with a native save dialog and the TUI uses typed paths.
- `ui/app.js`: renders row indices and per-character totals from the Rust projection. Its category keys and labels come from the shared catalog. The GUI keeps its interaction, collapse state, and selected rows locally.
- The desktop loads one immutable comparison into Rust and sends its revision with projection and export requests. Changing folders invalidates the revision. The webview drops responses from older view requests. The TUI uses the same rules directly and preserves the existing view preference format.

### Dump format facts (verified against real dumps)

- The mod writes JSON into **`.ini`** files. Both `.ini` and `.json` are accepted.
- Shape: `{modName, version, characterInventories: {<name>: {playerInventory[], stashInventory[], CharacterInfoData{name, level}}}}`, one character per dump.
- Legendary effects are in `ItemCardEntries[text=="DESC"].value`, one per line, with `¬`/`§` suffix markers.
- 4-star legendary mods carry their stars as a `¬¬¬¬ ` name prefix (`isLegendary` false, `numLegendaryStars` 0). `split_star_markers` turns that into stars.
- Rows are grouped by name + type. For legendaries, stars, item level and effects are added to the key.

## Refresh import

Windows and Linux share validation, storage, confirmation, and the same UI. Steam discovery supplies
platform-specific roots. Startup and folder selection load saved data. Refresh alone imports one snapshot
per case-insensitive character name. Exact names from the same source refresh silently unless the new
inventory is empty. Each dump is a complete snapshot. Refresh skips unchanged data. Confirmed replacements
use Overwrite to replace the whole snapshot or Cancel to keep the saved copy. The source stays read-only and settings and
managed snapshots use CRLF. Auto-detect validates the Steam candidates in priority order and reports the first
valid character, level, and status. It compares source hashes and timestamps and writes no snapshot.

Managed snapshots carry UUIDs, source fingerprints, hashes, and import times. Removal checks the selected
identity again and protects the active extractor source. The versioned `.bfisbackup` archive uses CRLF records,
with a 128 MiB total cap. Restore validates and stages every record before publishing a fresh directory.
Both executable variants take the same nonblocking OS lock in the user config folder before opening the inventory. The process holds the lock until exit. Only app-imported snapshots participate in backup/removal. Older manually copied source dumps remain readable.

The diagnostic log uses fixed event names and optional field-level validation descriptions. It omits paths,
character names, and inventory data and rotates two 128 KiB segments. About reports Cargo.lock library versions
and current main-process resident memory. A separately requested system report can include the install path.

Use rustup with the pinned toolchain. Version bumps are coordinated across the Cargo manifest and lock,
Tauri config, Arch recipe, Debian changelog, RPM spec, and man page. Update the changelog, open a development-to-main PR, and tag
the release after merge.

## Security model (keep it intact)

- **Write boundary.** The app stores its own preferences, item thumbnails, lock files and diagnostic log in its config folder, and writes character snapshots inside the selected dumps folder. It prompts before conflicting or empty replacements and snapshot removal. Restore publishes into a fresh subfolder of the selected destination. Extractor output is read-only. CSV, JSON and TXT exports, of filtered or selected rows, are written only to a destination chosen in a native save dialog (GUI) or to a new file path the user types (TUI). The TUI never overwrites an existing file.

- **Adding a command** means updating `COMMANDS` in `build.rs` and `capabilities/main.json` (an `allow-<kebab-name>` entry). The app manifest makes app commands deny-by-default.
- **No path from the webview.** The UI must never send a path; the folder is chosen through the Rust-side dialog. Plugin permissions (dialog, fs, etc.) are not granted to the webview.
- **Folder scan rules.** Top-level `.json`/`.ini` only. Symlinks are skipped, and size and file-count caps apply (`Limits`).
- **Untrusted dump data.** In `ui/app.js`, dump data is rendered with `textContent`/`createElement` only, never `innerHTML`.
- **CSP only in release builds.** The CSP in `tauri.conf.json` is enforced in release builds only, not under `cargo tauri dev`. Check CSP behavior with a release build.

The Windows terminal installer uses `packaging/windows/tui.nsi` and a separate per-user install location, Start menu entry, and uninstall registry key. Both Windows clients continue sharing app data and the single-instance lock.

## Desktop dependencies

The pinned Rust toolchain is also the declared supported compiler. Tauri 2.13 and Tauri Build 2.8
use the updated GTK bindings. The dialog plugin uses XDG Desktop Portal on Linux to avoid mixing
GTK binding versions. Test folder selection, manual source selection, and CSV, JSON, and TXT save dialogs
with a running portal and a file chooser backend. Windows continues to use native dialogs.

## Workflow

Work on `development`. Changes reach `main` only through PRs.

Run fmt, Clippy, tests, builds, and smoke checks locally. The private repo uses a local release workflow without paid CI services.

### Documentation standard

All code is fully documented:
- Every Rust file opens with `//!` docs that say what it is responsible for.
- Every item, public or private, has `///` docs. This includes fields, enum variants, constants and tests.
- Functions returning `Result` document `# Errors`, and functions that can panic document `# Panics`.
- Every function and top-level state value in `ui/app.js` has JSDoc. The file opens with an `@file` overview.
- Inline comments explain *why*, never *what*.

`[lints]` in `src-tauri/Cargo.toml` enforces the Rust side: `missing_docs`, `clippy::missing_docs_in_private_items`, `clippy::missing_errors_doc` and `clippy::missing_panics_doc`. `make lint` fails on any gap. The webview has no Node toolchain, so JSDoc coverage is checked by review. Check intra-doc links in each feature set with:

```bash
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --features tui --document-private-items
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --no-default-features --features tui --document-private-items
```

Public items must not link to private ones. Name private items in plain code spans instead. When you change behaviour, update its docs in the same edit.

The shared SVG templates in `ui/index.html` adapt `ui/brand/refresh-brahmin.svg` and
`ui/brand/resting-brahmin.svg`. CSS drives the header walk, the two-brahmin About scene, resting poses,
and Refresh feedback. Motion pauses on focus loss and while a modal obscures the main view. A single
F1 Help preference and system reduced motion disable every pose's animation.

### Native parity smoke test

Run with synthetic dumps on Linux (Arch, WebKitGTK and a working portal) and native Windows
(WebView2 and a console). Check both executables from the packaged builds. A Windows cross-build
verifies compilation and packaging. Record native runtime results separately.

1. Start the app and choose a saved folder. Check that both actions display existing data without writing a dump.
2. Refresh with both Steam candidates present. Check that the newer valid file wins, Data wins a tie, and an invalid preferred file falls back to the valid candidate.
3. Pick a source using the native dialog, refresh via F5, and verify the saved notice and character level. Select Auto-detect and confirm Steam discovery resumes on the next Refresh.
4. Refresh the same source unchanged, then change its contents. Verify the skip and silent update respectively. Import a case-only or empty replacement, checking Cancel and Overwrite and comparing the other character's file.
5. Inspect the saved file for CRLF. Check the header and About walks, both empty views, and the working and saved Refresh poses. Toggle F1 motion, test system reduced motion, and verify pausing when unfocused. Check About at 720p and at around 1000 pixels wide.
6. Back up imported snapshots, restore into a new folder, and compare IDs, counts and timestamps. Cancel and then confirm removal. Verify the original extractor output and other snapshots are intact.
7. Open About, copy build and system information, and verify that the diagnostic log omits inventory data. Check source preview, filters, selected and filtered exports, and snapshots in the terminal build. Verify the same export scopes and saved-path feedback in the GUI. Launch GUI then TUI, and reverse the order, to check the shared instance lock. Close or terminate the first client and launch the other.
8. Check that Inventory and Characters are the available tabs. Open F1 help and verify the import and viewing instructions. Compare any existing mod configuration files and backups against their pre-test copies.

The Inventory tab groups items in a fixed category order and remembers filters, collapse state, and the selected tab.
Bobbleheads and recognized magazine series are grouped by display name when the dump has a general category.
The resting brahmin is original SVG art in `ui/brand/resting-brahmin.svg`, based on the refresh character.

### Item details and Fallout Wiki references

The desktop detail panel loads user-selected images from the app profile on demand. Rust opens PNG or JPEG
through the native picker, bounds input and decode size, and stores an atomic PNG thumbnail up to 480 pixels
per edge. The image key is a hash of item type and normalized name, so rolls share a thumbnail. The GUI
uses a local data URL and the image picker stays outside the webview. Removing a thumbnail leaves the
original image alone. The `image` and `base64` dependencies are desktop-only.

The bundled catalog is verified against Fallout Wiki’s MediaWiki Action API at `https://fallout.fandom.com/api.php` (MediaWiki 1.43.10, JSON format version 2, verified 2026-11-28). Rust opens only catalogued article URLs on that host in the default browser. The app sends no inventory data to the wiki.

Fallout Wiki (Nukapedia) attributes community text under CC BY-SA 3.0 unless otherwise marked. The starter catalog’s candidate images have Fallout 4 or Fallout 76 game-asset copyright tags on their file pages. Links ship without those assets. When an eligible file’s license is verified, fetch it only when visible, retain file-level attribution, and link to its source and license.
