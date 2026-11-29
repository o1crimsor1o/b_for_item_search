# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

B for Item Search is an inventory viewer and dump importer for Windows and Linux, built with Tauri v2. It reads a folder of Invent-O-Matic-Stash (Fallout 76 mod)
dumps and shows a per-item, per-character comparison of inventory and stash. It holds no history: the newest dump for
each character is all that counts. Branding matches the sibling app `b_for_brahmin` (palette and type from its
`src/theme.py`, emblem from `src/brand/icon.png`).

## Commands

From the repo root, the `Makefile` wraps the common commands:

```bash
make                     # Linux release binary (cargo tauri build --no-bundle)
sudo make install        # binary + docs/b-for-item-search.1 under PREFIX (default /usr/local); never builds
make win                 # Windows setup .exe via cargo-xwin (checks prerequisites first)
make test / make lint    # cargo test / fmt --check + clippy -D warnings
```

`packaging/arch/PKGBUILD` (`b-for-item-search-git`) clones `main` over `git+ssh` (the repo is private) and runs:
- `make CARGO_ARGS=--frozen`
- `cargo test --frozen`
- `make install DESTDIR=$pkgdir PREFIX=/usr`

To test unmerged changes, run makepkg on a copy whose `source=` points to `git+file://<repo>#branch=development`.

The Wayland `app_id` is `b-for-item-search`, which must match `packaging/linux/b-for-item-search.desktop`. If it doesn't, KDE shows a generic "W" window icon instead of the brand icon.

Release binaries come from `cargo tauri build`, never plain `cargo build`. Plain `cargo build` produces a dev-mode binary without the embedded UI or the CSP.

`install` refuses to run when the build is out of date (`make -q build`), so cargo never runs as root. When you change user-visible behaviour, update all three places that describe it: `docs/b-for-item-search.1` (the man page), the F1 help `<dialog>` in `ui/index.html` (the Windows equivalent), and the README.

The raw commands run from `src-tauri/`:

```bash
cargo tauri dev --no-watch                       # run the app (Linux: WebKitGTK 4.1)
cargo test                                       # unit tests
cargo test legendary                             # a single test by name filter
cargo test -- --ignored --nocapture real_dumps   # smoke test against real dumps in ../dumps (git-ignored)
cargo clippy --all-targets -- -D warnings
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
- `src-tauri/src/settings.rs`: persists the folder and manual source in the app config directory.
- `ui/app.js`: all filtering, sorting and rendering happen client-side on the `Comparison` JSON.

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
inventory is empty. Conflicts offer Overwrite and Cancel. The source stays read-only and settings and
managed snapshots use CRLF.

Use rustup with the pinned toolchain. Version bumps are coordinated across the Cargo manifest and lock,
Tauri config, Arch recipe, and man page. Update the changelog, open a development-to-main PR, and tag
the release after merge.

## Security model (keep it intact)

- **Write boundary.** The app stores its own preferences and writes character snapshots inside the selected dumps folder. It prompts before conflicting or empty replacements. Extractor output is read-only. Filtered CSV and JSON exports are written only to a destination chosen in a native save dialog.

- **Adding a command** means updating `COMMANDS` in `build.rs` and `capabilities/main.json` (an `allow-<kebab-name>` entry). The app manifest makes app commands deny-by-default.
- **No path from the webview.** The UI must never send a path; the folder is chosen through the Rust-side dialog. Plugin permissions (dialog, fs, etc.) are not granted to the webview.
- **Folder scan rules.** Top-level `.json`/`.ini` only. Symlinks are skipped, and size and file-count caps apply (`Limits`).
- **Untrusted dump data.** In `ui/app.js`, dump data is rendered with `textContent`/`createElement` only, never `innerHTML`.
- **CSP only in release builds.** The CSP in `tauri.conf.json` is enforced in release builds only, not under `cargo tauri dev`. Check CSP behavior with a release build.

## Desktop dependencies

The pinned Rust toolchain is also the declared supported compiler. Tauri 2.13 and Tauri Build 2.8
use the updated GTK bindings. The dialog plugin uses XDG Desktop Portal on Linux to avoid mixing
GTK binding versions. Test folder selection, manual source selection, and CSV/JSON save dialogs
with a running portal and a file chooser backend. Windows continues to use native dialogs.

## Workflow

Work on `development`. Changes reach `main` only through PRs.

There's no CI, on purpose. The repo is private, and GitHub Actions minutes cost the owner money. Don't add GitHub
Actions workflows or any other paid service. Run fmt, clippy and the tests locally before opening a PR.

The inline header SVG in `ui/index.html` adapts the original drawing in `ui/brand/refresh-brahmin.svg`. CSS animates the walk and turns across the header, with quicker steps during Refresh. Motion pauses when the app loses focus or becomes hidden. The F1 Help preference and the system reduced-motion setting both keep the brahmin still.

### Import parity smoke test

Run on Linux and native Windows with synthetic dumps.

1. Start the app and choose a saved folder. Check that both actions display existing data without writing a dump.
2. Refresh with both Steam candidates present. Check that the newer valid file wins, Data wins a tie, and an invalid preferred file falls back to the valid candidate.
3. Pick a source using the native dialog, refresh via F5, and verify the saved notice and character level. Select Auto-detect and confirm Steam discovery resumes on the next Refresh.
4. Refresh the same source unchanged, then change its contents. Verify the skip and silent update respectively. Import a case-only or empty replacement, checking Cancel and Overwrite and comparing the other character's file.
5. Inspect the saved file for CRLF. Check the header brahmin’s walk and turns, including its quicker steps during Refresh, then verify the F1 preference, reduced motion, and pause on focus loss.
6. Check that Inventory and Characters are the available tabs. Open F1 help and verify the import and viewing instructions. Compare any existing mod configuration files and backups against their pre-test copies.

The Inventory tab groups items in a fixed category order and remembers filters, collapse state, and the selected tab.
Bobbleheads and recognized magazine series are grouped by display name when the dump has a general category.
The resting brahmin is original SVG art in `ui/brand/resting-brahmin.svg`, based on the refresh character.

### Fallout Wiki references

The bundled catalog is verified against Fallout Wiki’s MediaWiki Action API at `https://fallout.fandom.com/api.php` (MediaWiki 1.43.10, JSON format version 2, verified 2026-11-28). Rust opens only catalogued article URLs on that host in the default browser. The app sends no inventory data to the wiki.

Fallout Wiki (Nukapedia) attributes community text under CC BY-SA 3.0 unless otherwise marked. The starter catalog’s candidate images have Fallout 4 or Fallout 76 game-asset copyright tags on their file pages. Links ship without those assets. When an eligible file’s license is verified, fetch it only when visible, retain file-level attribution, and link to its source and license.
