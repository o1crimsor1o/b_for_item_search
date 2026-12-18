<p align="center"><img src="docs/banner.png" alt="B for Brahmin Item Search: the pink two-headed brahmin badge with a magnifier" width="100%"></p>

<h1 align="center">B for Brahmin Item Search</h1>

<p align="center"><strong>Find what each of your Fallout 76 characters is carrying.</strong><br>
Compare inventory and stash side by side in a desktop window or a terminal.</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#install">Install</a> ·
  <a href="#using-the-app">Controls</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

> [!NOTE]
> The working tree reports version **0.11.1**.
> See the [verification matrix](plan.md#build-and-verification-status) for what has run and what still needs a native test.

## Which Brahmin app do I need?

Use **Item Search** to answer questions like “Which character has my spare armor?” Use [B for Brahmin Manager](https://github.com/o1crimsor1o/b_for_brahmin) to choose or arrange mods, [B for Bundle](https://github.com/o1crimsor1o/b_for_bundle) to pack loose-file mods into one BA2, or [Publisher and Pack Installer](https://github.com/o1crimsor1o/b_for_brahmin_downloader) to share or install a mod pack.

## Quick start

1. In Fallout 76, open your stash box and run the [Invent-O-Matic-Stash extractor](https://github.com/MsZelia/Invent-O-Matic-Stash). It writes JSON into `itemsmod.ini`.
2. Open **B for Brahmin Item Search**. Choose a folder for saved snapshots. An empty folder works, and you can also open one containing previously copied `.ini` or `.json` dumps.
3. Use **Auto-detect** to preview the Steam dump, or **Choose source file** to select it by hand. The preview shows the character, level, and freshness against the saved snapshot.
4. Press **Refresh** to import. Repeat after extracting another character, then compare their holdings in **Inventory**.

**New** means the character is unsaved or the dump is newer. **Current** means the contents match the saved snapshot. **Older** means changed contents with an earlier timestamp. **Different** means changed contents with equal or unavailable timestamps.

<p align="center"><img src="ui/brand/resting-brahmin.svg" width="100" alt=""></p>

## If you cannot find a character

Open the stash box on that character and run the extractor again. In Item Search, choose **Auto-detect** or pick the file yourself, then press **Refresh**. Look at the file and character name the app shows before replacing an older copy.

Press **F1** for help or run `man b-for-item-search` on Linux for the full list of controls.

## Using the app

| To… | Do this |
|---|---|
| Find a specific roll | Search item names and legendary effects. Try `3 star explosive` or `stars:3`. Different rolls stay on separate rows. |
| Compare holdings | Switch among **Both**, **Inventory**, and **Stash**. Use **Held by 2+ characters** to see shared items, **Legendary only** to hide everything else, or filter to one character. Sort by name, total quantity, or one character's quantity. |
| Narrow the list | Use **Categories** to show or hide groups. Collapse groups independently of your filters. |
| Export results | Choose **Filtered results** or tick item rows and choose **Selected rows**. Save as CSV, JSON, or TXT. |
| Open a reference | Select an item name marked **Wiki ↗** to open its verified Fallout Wiki page in your browser. |
| Inspect an item | On desktop, **Details** shows the roll, holdings, and an optional local item image. In the terminal, press <kbd>i</kbd> for details. |
| Manage saved copies | In **Characters**, check timestamps, remove an imported snapshot with confirmation, or back up and restore imported snapshots. |

### Desktop and terminal shortcuts

| Action | Desktop | Terminal |
|---|---|---|
| Help | <kbd>F1</kbd> | <kbd>F1</kbd> or <kbd>?</kbd> |
| Choose snapshots folder | <kbd>Ctrl+O</kbd> or **Choose folder** | <kbd>o</kbd> or <kbd>Ctrl+O</kbd> |
| Pick source / Steam preview | **Choose source file** / **Auto-detect** | <kbd>p</kbd> / <kbd>a</kbd> |
| Import | <kbd>F5</kbd> or <kbd>Ctrl+R</kbd> | <kbd>F5</kbd> or <kbd>r</kbd> |
| Search | <kbd>/</kbd> or <kbd>Ctrl+F</kbd> | <kbd>/</kbd> or <kbd>Ctrl+F</kbd> |
| Switch views | **Inventory** / **Characters** tabs | <kbd>Tab</kbd> |
| About | **About** | <kbd>F2</kbd> |

The terminal uses typed paths. Press <kbd>←</kbd> or <kbd>→</kbd> to move through character columns and <kbd>i</kbd> for an item's full holdings.

> [!TIP]
> Both clients share the same folder, source, and snapshots. Close the open client before switching. A shared lock allows one interactive instance per user profile.

### Export inventory

**Filtered results** exports every row matching the current filters, including collapsed categories. The desktop and terminal produce the same file contents for the same inventory, filters, and selection.
Tick the **Select** boxes for a subset, or use **Select filtered** to select every matching row.
**Selected rows** exports the checked rows that still match the filters. **Clear selection** returns to
filtered export. Reopening the saved inventory clears the selection.

All formats include item names, categories, legendary details, totals, and holdings for the selected
characters and inventory/stash view. **CSV** is for spreadsheets, **JSON** is structured data, and
**TXT** groups a plain-text list by category. Choose the file in the desktop save dialog. The app shows
the saved path afterward.

In the terminal, press <kbd>Space</kbd> to tick a row, <kbd>A</kbd> to select filtered rows, <kbd>x</kbd>
to clear, and <kbd>z</kbd> to switch scope. Use <kbd>e</kbd>, <kbd>E</kbd>, or <kbd>T</kbd> for CSV, JSON,
or TXT, then enter a new file path.

### Item images

Open **Details → Choose item image** to attach a local Fallout item image as PNG or JPEG. The desktop stores a thumbnail in your app profile and shares it across rolls of the same item. Replace or remove the thumbnail from the same panel. Wiki links always open Fallout item pages.

### Snapshots, diagnostics, and motion

Each dump is a complete snapshot. Refresh skips unchanged data and replaces the saved snapshot after a valid update. When a replacement needs confirmation, choose **Overwrite** to use the incoming snapshot or **Cancel** to keep the saved one.

Imported snapshots take precedence over manually copied dumps for the same character. Among manually copied dumps, the newest file wins. Removing an imported copy can reveal an older manually copied dump.

**Back up snapshots** writes the imported copies in the current scan to a new `.bfisbackup` file, up to 128 MiB. It refuses to run, and names the files, if the scan skipped anything. **Restore backup** creates and opens a new folder under the location you choose and preserves record IDs and import times. Refresh always re-reads the source for a restored snapshot instead of trusting its saved file stamp, because that stamp may come from another computer. Back up manually copied dumps by copying their files.

**About** shows the version, repository, build revision and target, compiler, libraries, webview runtime, and main-process resident memory. Copy build info, the diagnostic log, or system info. System info may include the detected game install path. The terminal can print the equivalent reports with `--about`, `--diagnostics`, and `--system-info`.

The desktop brahmin walk in the header and About, rest in empty views, and react during Refresh. **F1 → Animate brahmin** controls all poses. Motion also respects the operating system's reduced-motion setting and pauses when the app loses focus.

## Install

| Platform | Route |
|---|---|
| Arch Linux / CachyOS | [Build the pacman package](#arch-linux) |
| Debian | [Build from the Debian recipe](#debian-and-fedora) |
| Fedora | [Build from the RPM spec](#debian-and-fedora) |
| Other Linux | [Build and install from the checkout](#manual-linux-install) |
| Windows x64 | [Use the GUI or TUI setup executable](#windows) |

### Arch Linux

Install `base-devel` and `cargo-tauri`. From the repo root, build the committed checkout and install the result:

```bash
make aur
sudo pacman -U dist/b-for-item-search-git-*.pkg.tar.zst
```

To build `main` straight from GitHub instead, run `makepkg -si` in `packaging/arch`. Either way the package is `b-for-item-search-git`. Remove it with `sudo pacman -R b-for-item-search-git`.

### Debian and Fedora

`make deb` and `make rpm` package both clients, the launcher, icons, and man page from the committed checkout into `dist/`.

<details>
<summary>Packaging dependencies</summary>

Install the pinned Rust toolchain and Tauri CLI 2.13 using the [source build setup](#build-from-source). The targets fetch the locked Cargo dependencies, then build offline.

**Debian** uses [`debian/`](debian/). Install `devscripts`, `build-essential`, `debhelper`, `pkgconf`, `libgtk-3-dev`, `librsvg2-dev`, `libwayland-dev`, and `libwebkit2gtk-4.1-dev`, then:

```bash
make deb
sudo apt install ./dist/b-for-item-search_*.deb
```

**Fedora** uses the [RPM spec](packaging/rpm/b-for-item-search.spec). Install `rpm-build` and the spec's `BuildRequires` (`sudo dnf builddep packaging/rpm/b-for-item-search.spec`), then:

```bash
make rpm
sudo dnf install ./dist/b-for-item-search-*.rpm
```

</details>

### Manual Linux install

Prepare the [source build prerequisites](#build-from-source), then build as your normal user:

```bash
make linux
sudo make install install-tui
man b-for-item-search
```

The commands are `b-for-item-search-gui` and `b-for-item-search-tui`. For a user-local install, run `make install install-tui PREFIX="$HOME/.local"`. Use the same prefix with `make uninstall uninstall-tui` when removing it.

If you installed the old unsuffixed `b-for-item-search` using `make install`, uninstall it using that release's Makefile and the same prefix before installing these clients.

### Windows

From a Linux build host, run `make win` with the [Windows cross-build prerequisites](#windows-cross-build) installed. Both setup files are written to `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/`.

- **GUI** uses WebView2 and appears in the Start menu as **B for Item Search**.
- **TUI** has a separate per-user installer and appears as **B for Item Search (Terminal)**.
- An older **B for Brahmin Item Search** installation has a separate entry. If removing it, keep its existing app data.

The local installers are unsigned. On native Windows, use `cargo tauri build` from `src-tauri` for the GUI. Build the standalone terminal executable there with `cargo build --release --locked --no-default-features --features tui --bin b-for-item-search-tui`.

## Build from source

Install Rust via [rustup](https://rustup.rs) so Cargo uses the version pinned in [`rust-toolchain.toml`](rust-toolchain.toml). For the GUI, install Tauri CLI:

```bash
cargo install tauri-cli --version "~2.13" --locked
```

The Linux GUI needs WebKitGTK 4.1 and the GTK development libraries. For native file dialogs, run a desktop session with XDG Desktop Portal and an appropriate file chooser backend. The terminal-only build can compile without GTK or a webview. On Arch, run `make linux TAURI_CLI=/usr/bin/cargo-tauri` to select the distribution CLI explicitly.

| Target | Output |
|---|---|
| `make` | Both Linux executables and both Windows installers from a Linux build host |
| `make linux` | Both Linux executables in `src-tauri/target/release/` |
| `make linux-gui` / `make linux-tui` | One Linux executable |
| `make win` | Both Windows NSIS installers |
| `make win-gui` / `make win-tui` | One Windows NSIS installer |
| `make lint test` | Formatting, Clippy with documentation lints, and shared backend and TUI tests |

Run the desktop in development with `cargo tauri dev` from `src-tauri`. Use the Tauri release targets to verify the embedded frontend and content security policy. The frontend uses HTML, CSS, and JavaScript with no Node build step. Both clients use the same Rust search, category, quantity, sorting, and export rules.

### Windows cross-build

1. Add `x86_64-pc-windows-msvc` with `rustup target add x86_64-pc-windows-msvc` from the repo root.
2. Install `cargo-xwin`, Clang, LLD, and LLVM. The first cross-build may fetch the Windows SDK and C runtime.
3. Install NSIS with x86 Unicode stubs and plugins for the x64 app installers. The Arch AUR recipe may require building with `TARGET_ARCH=x86` and `ZLIB_W32=/usr/i686-w64-mingw32/`.
4. Run `make win`, or select `make win-gui` or `make win-tui`.

## Local data and privacy

- Refresh reads the selected extractor output and saves a CRLF snapshot in the chosen folder. Conflicting or empty replacements and snapshot removal ask for confirmation.
- Folder scans consider the 100 newest eligible top-level `.ini` and `.json` files, up to 32 MiB each. Refresh imports cap the extractor file at 20 MiB.
- Desktop paths are selected through native dialogs. The webview uses an explicit command allowlist and renders dump data as text. Release builds enforce a CSP.
- Inventory and wiki link resolution work offline. Opening a verified wiki link hands it to the browser. The local diagnostic log never records paths, character names, or item contents. Verbose import logging adds only which dump field failed validation.
- Settings, item thumbnails, and the diagnostic log live in the app config folder: `%APPDATA%\io.github.o1crimsor1o.inventoryviewer` on Windows and `~/.config/io.github.o1crimsor1o.inventoryviewer` on Linux.

## Security check

Item Search keeps your settings and inventory copies on your computer. See the [family security check](https://github.com/o1crimsor1o/b_for_brahmin_downloader/blob/development/docs/security-audit.md) for what was tested and what is still open.

## Project links

[Roadmap and release checks](plan.md) · [Developer guide and documentation standard](CLAUDE.md#documentation-standard) · [Synthetic fixtures](tests/fixtures/README.md) · [Man page](docs/b-for-item-search.1) · [MIT license](LICENSE)

Part of the [B for Brahmin](https://github.com/o1crimsor1o/b_for_brahmin) family of Fallout 76 tools. Unaffiliated with Bethesda.

## Shared branding

The desktop and terminal headers use the shared pink B for Brahmin badge. The terminal keeps a text-only layout in smaller windows. Packaged icons are tracked in the [development plan](plan.md#shared-branding-status).
