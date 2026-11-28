<p align="center"><img src="ui/brand/emblem.png" alt="B for Brahmin emblem" width="96"></p>

<h1 align="center">B for Brahmin Item Search</h1>

<p align="center">
  <b>See what every Fallout 76 character is holding, side by side.</b><br>
  Point it at a folder of <a href="https://github.com/MsZelia/Invent-O-Matic-Stash">Invent-O-Matic-Stash</a> dumps and it
  shows each item's count per character, in inventory and stash.
</p>

## What it does

| | |
|---|---|
| **One table, every character** | A column per character, plus a total. Click a column header to sort by it. |
| **Inventory, stash or both** | Switch between them, and every count and total follows. |
| **Find things fast** | Search item names *and* legendary effects, filter by type, show only items held by 2+ characters or only legendaries. |
| **Legendaries kept apart** | Different star rolls of the same weapon get their own rows, with the effects listed underneath. |
| **Always current** | It reads the folder each time you press Refresh and keeps no history. The newest dump for each character wins. |

## Using it

1. In game, run Invent-O-Matic's extractor at your stash box. It writes a JSON dump (by default an `.ini` file such as
   `itemsmod.ini`) for the character you're on.
2. Copy that file into one folder, one file per character (for example `Main.ini`, `Mule.ini`). `.json` works too.
3. Open Item Search, press **Choose folder** (<kbd>Ctrl</kbd>+<kbd>O</kbd>) and pick that folder. It's remembered for next time.
4. After a new dump, press **Refresh** (<kbd>F5</kbd>).

<kbd>/</kbd> or <kbd>Ctrl</kbd>+<kbd>F</kbd> jumps to search; <kbd>Esc</kbd> clears it.

## Security

The app reads one folder and nothing else:

- **Read-only, one folder.** Only `.json` and `.ini` files directly inside the folder you pick are read. It doesn't
  go into subfolders or follow symlinks, and files over 32 MB or beyond the 100 newest are skipped. The only file it
  writes is its own setting that remembers the folder.
- **The page can't pick paths.** The folder is chosen in a native dialog on the Rust side. The web UI never passes a
  path, so it can only ask for "the folder you chose".
- **Deny by default.** The UI is granted exactly three app commands. It has no access to the filesystem, shell, network,
  HTTP or dialog plugins. A strict Content Security Policy blocks remote content, inline scripts and `eval`.
- **Dump data is treated as untrusted.** Item names and effects are shown as plain text and never interpreted as HTML.
- **Offline.** No updater, no telemetry, no network requests.

## Building

You need Rust (stable) and the Tauri CLI: `cargo install tauri-cli --version "~2.13" --locked`. Linux builds also need
WebKitGTK 4.1.

```bash
cd src-tauri
cargo tauri dev        # run it
cargo test             # unit tests
cargo tauri build      # installers in target/release/bundle/
```

Windows installers (NSIS `.exe` and `.msi`) are built by the **Windows build** GitHub Actions workflow on every push.
Download them from the run's artifacts.
