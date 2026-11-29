<p align="center"><img src="ui/brand/emblem.png" alt="B for Item Search emblem: two brahmin heads in a pink ring on berry" width="96"></p>

<h1 align="center">B for Item Search</h1>

<p align="center">
  <b>Import, search, and compare your Fallout 76 characters’ inventories and stashes.</b><br>
  This desktop companion reads <a href="https://github.com/MsZelia/Invent-O-Matic-Stash">Invent-O-Matic-Stash</a>
  exports on Windows and Linux. Generate the dump in game, then press Refresh to save the current snapshot and compare it with your other characters.
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#using-it">Using it</a> ·
  <a href="#security">Security</a> ·
  <a href="#building-from-source">Building</a>
</p>

## What it does

| | |
|---|---|
| **Grouped inventory** | Expand category sections, see subtotals, and sort by name or quantity. |
| **Inventory, stash or both** | Switch between them, and every count and total updates. In Both mode, a cell shows the inventory/stash split when an item is in both places. |
| **Find things fast** | Search item names *and* legendary effects (`explosive`, `ammo capacity`). Filter by character and category, show only items held by 2+ characters, or show only legendaries. |
| **Legendaries kept apart** | Different rolls of the same weapon get their own rows, with stars, level and every effect listed. 4-star legendary mods show their stars too. |
| **Refresh-triggered imports** | Locate the Steam dump automatically or choose an export manually. Each character keeps one current imported snapshot. |
| **Fallout Wiki references** | Open verified item pages in your browser. The app selects links from a bundled catalog. |
| **Character snapshots** | See whether each snapshot was imported or read from a saved file, along with its update time. |
| **Tells you what it skipped** | Broken, oversized or unrecognised files are listed in a warning instead of being silently ignored. |

The roadmap covers item images and character data management.

## Install

There are no prebuilt downloads: build it from this repo. You need Rust and the Tauri CLI
(`cargo install tauri-cli --version "~2.13" --locked`). See [Building from source](#building-from-source) for details.

### Arch Linux

A PKGBUILD in `packaging/arch/` builds the latest `main` and installs it as a pacman package called
`b-for-item-search-git`. The repo is private, so makepkg clones it over SSH and needs your GitHub SSH key loaded.

```bash
cd packaging/arch
makepkg -si           # also installs build deps (cargo, cargo-tauri) and runtime deps (webkit2gtk-4.1 …)
```

Run `makepkg -si` again to update. `sudo pacman -R b-for-item-search-git` removes it.

### Other Linux

You also need WebKitGTK 4.1, XDG Desktop Portal, and a file chooser backend for your desktop, such as the KDE or GTK portal backend. Build as your normal user, then install:

```bash
make                  # build
sudo make install     # /usr/local/bin/b-for-item-search, man page, menu entry and icons
man b-for-item-search
```

Either way, **B for Item Search** appears in your app menu with the brahmin badge icon. The menu entry also
supplies the window's icon on Wayland, where KDE otherwise shows a generic "W".

`PREFIX` changes where it goes, for example `make install PREFIX=$HOME/.local` (no sudo needed). `sudo make uninstall`
removes it again. `sudo make install` won't build anything: if the build is out of date, it tells you to run `make`
first, so cargo never runs as root.

If you installed an earlier release with `make install`, run `make uninstall` from that release using the
same prefix and permissions you used to install it. Then install the renamed build.

### Windows

Windows 10 or 11 (the WebView2 runtime it needs is already part of Windows). From Linux, run `make win`
([setup below](#building-the-windows-installer-on-linux)) and copy the setup `.exe` it prints to your Windows PC. Or
build the installer on the Windows PC itself:

1. Install [Rust](https://rustup.rs) with the default MSVC toolchain (the installer offers the Visual Studio C++ Build
   Tools if they're missing).
2. Install the Tauri CLI: `cargo install tauri-cli --version "~2.13" --locked`
3. In this repo's `src-tauri` folder, run `cargo tauri build`.
4. Run the setup it creates: `target\release\bundle\nsis\*-setup.exe` (an `.msi` is under `bundle\msi\` too).

The renamed Windows installer has a separate install entry. To avoid duplicate shortcuts, uninstall
**B for Brahmin Item Search** before installing **B for Item Search** and leave any option to delete app data unchecked.

Your own build isn't code-signed, so Windows SmartScreen may warn the first time. Choose **More info › Run anyway**.

### Building the Windows installer on Linux

Tauri can cross-compile the setup `.exe` from Linux (NSIS installer only, no `.msi`). This has been tested on Arch.

1. Use **rustup**, not the distro's `rust` package, and add the Windows target:
   `rustup default stable && rustup target add x86_64-pc-windows-msvc`
2. Install `cargo-xwin`, plus `clang`, `lld` and `llvm` (for `lld-link` and `llvm-rc`).
3. Install **NSIS built for x86**. Tauri's installer is always 32-bit, so `makensis` needs the `x86-unicode` stubs and
   plugins. On Arch, the AUR `nsis` package builds amd64 only by default. In its PKGBUILD, set `TARGET_ARCH=x86` and
   `ZLIB_W32=/usr/i686-w64-mingw32/` (this needs `mingw-w64-gcc` and `mingw-w64-zlib`), then rebuild it with
   `makepkg -sif`.
4. Build with `make win`. It checks for everything above first, then runs
   `cargo tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis`.
   On the first run, `cargo-xwin` downloads Microsoft's Windows SDK and C runtime, and accepts their license for you.
   The setup ends up in `target/x86_64-pc-windows-msvc/release/bundle/nsis/`.

## Using it

1. **Dump each character.** In game, open your stash box and run Invent-O-Matic's item extractor. It writes the
   character's inventory and stash as JSON, into a file ending in `.ini`.
2. **Choose a destination.** Use an empty folder or one containing your existing `.ini` and `.json` dumps.
3. **Open the folder.** In Item Search, press **Choose folder** and pick that folder. It's remembered next time.
4. **Refresh after a new dump.** Press **Refresh** to import your current dump. Use **Choose source file** to set the exact dump path, or **Auto-detect** to see the Steam candidate. The source line shows the path Refresh used, including when it falls back to another candidate.

| Key | Does |
|---|---|
| <kbd>F1</kbd> | Help, the in-app version of the man page |
| <kbd>F5</kbd> | Refresh: import the current dump and reload the folder |
| <kbd>Ctrl</kbd>+<kbd>O</kbd> | Choose folder |
| <kbd>/</kbd> or <kbd>Ctrl</kbd>+<kbd>F</kbd> | Jump to search |
| <kbd>Esc</kbd> | Clear the search, or close help |

> [!TIP]
> Each character's dump only needs its own file name in the folder. When a character appears in more than one file,
> a managed import takes precedence. Among older manually copied dumps, the most recently saved file wins.

The Inventory tab remembers category visibility, collapsed sections, search, character filters, and sorting. The Characters tab shows each snapshot’s import or saved-file time.

The two-headed brahmin in the header walks back and forth while you browse and takes quicker steps during Refresh. Open **F1 Help**
and uncheck **Animate the header brahmin** to keep it still. The app also honors your system’s reduced-motion preference.

### Search and export

Type `3 star tacos` to find item names or legendary effects containing “tacos” with exactly three stars.
Use `stars:3` on its own to find every three-star item. In **Categories**, check the sections you want,
or use **Only** beside one category and **Show all** to restore them. Click a section heading to toggle it,
or use **Collapse all** and **Expand all** in the results header.

**Export CSV** and **Export JSON** save the current results, including items in collapsed sections.
Category, character, search, and inventory/stash filters apply to the export. To use Google Sheets,
open your sheet and choose **File → Import** to upload the CSV.

## Security

B for Item Search reads your saved dump folder and the selected or detected extractor output.

- **Local files.** The saved-folder scan reads the 100 newest eligible `.json` and `.ini` files up to 32 MiB each. Refresh checks the separately selected or detected source, with a 20 MiB import limit. It saves a CRLF snapshot in the chosen folder and asks before conflicting or empty replacements. Exports use a separate native save dialog.
- **The page can't choose paths.** The folder is picked in a native dialog handled by the Rust backend, so the window's
  web page never passes a path. It can only ask for "the folder you chose".
- **Deny by default.** The page may call only the app's explicitly permitted commands. It has no access to the filesystem,
  shell, network, HTTP or dialog plugins. A strict Content Security Policy blocks remote content, inline scripts and
  `eval`.
- **Dump data is untrusted.** Item names and effects are always shown as plain text, never interpreted as HTML.
- **Offline inventory.** The app imports, searches, and resolves item links locally. Opening a wiki link hands its verified Fallout Wiki URL to your browser.

## Building from source

Use rustup to select the Rust version pinned in `rust-toolchain.toml`, and install the Tauri CLI:

```bash
cargo install tauri-cli --version "~2.13" --locked
```

On Linux, install the system dependencies described under [Other Linux](#other-linux).
The frontend in `ui/` uses plain HTML, CSS, and JavaScript.

| Command | Does |
|---|---|
| `make` | Build the Linux binary (`src-tauri/target/release/b-for-item-search`) |
| `sudo make install` / `sudo make uninstall` | Install or remove the binary, man page, menu entry and icons under `PREFIX` (default `/usr/local`) |
| `make win` | Build the Windows setup `.exe` |
| `make test` | Unit tests |
| `make lint` | `cargo fmt --check` and clippy with warnings as errors |
| `make clean` | Delete build output |

To run it while working on it, use `cd src-tauri && cargo tauri dev`. Use `cargo tauri build` rather than a plain
`cargo build` for a real binary: it embeds the UI and enables the release-only protections such as the CSP.

To smoke-test against your own dumps, put them in `dumps/` at the repo root (git-ignored), then from `src-tauri` run
`cargo test -- --ignored --nocapture real_dumps`.

There's no CI. Before opening a pull request, run `make lint test`.

## Project layout

| Path | What's there |
|---|---|
| `src-tauri/src/inventory/` | Reading dumps and building the comparison. Plain Rust with no Tauri parts, and its unit tests. |
| `src-tauri/src/commands.rs` | Commands the window can call |
| `src-tauri/capabilities/main.json` | Permissions for the app’s commands |
| `ui/` | The window: `index.html` (including the F1 help), `app.js`, `style.css` and brand art |
| `docs/b-for-item-search.1` | The man page |
| `Makefile` | Build, install and Windows targets |
| `packaging/arch/PKGBUILD` | Arch package (builds `main` over SSH) |
| `packaging/linux/` | The desktop menu entry |

## License

[MIT](LICENSE)

---

Part of the **B for Brahmin** family of Fallout 76 tools, which shares its look with
[B for Brahmin](https://github.com/o1crimsor1o/b_for_brahmin). Item data comes from
[Invent-O-Matic-Stash](https://github.com/MsZelia/Invent-O-Matic-Stash) by MsZelia. Not affiliated with Bethesda.
