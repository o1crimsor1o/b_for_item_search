# B for Item Search Development Plan

> **Status:** Active development roadmap
>
> **Last updated:** 2026-11-30
>
> **Current milestone:** Verify the unreleased desktop and terminal changes on the 0.10.1 working-tree version.

[Build status](#build-and-verification-status) · [Release checklist](#9-documentation-and-release-checklist) · [Next steps](#10-remaining-implementation-order)

## How to use this plan

- Items marked **(decided)** are settled policy: implement them as written, do not reinterpret or redesign them.
- Items in **section 11 (Open questions)** are unsettled: do not silently guess. Either defer the affected feature until the question is answered, or propose a concrete solution in the PR description and wait for approval.
- Defaults that this plan specifies with concrete numbers are *initial values*: implement them centralized in one documented constants/validation module, not scattered as magic numbers, so tuning is a one-place change.
- Existing repo conventions live in the repo’s `CLAUDE.md`, including the workflow, service policy, and branding sources. Consult it before coding.
- When this plan and repo code disagree, the plan's (decided) policies win; flag the discrepancy in the PR description.
- Every feature ends in the section 9 release checklist; parity (section 0) is verified, not assumed.

## 0. Cross-platform parity rule

- Windows and Linux versions must not stray from each other: the same features, the same options, the same UI, and the same behavior on both platforms.
- Platform-specific code is limited to what cannot be shared (filesystem paths, registry access, Proton prefixes, packaging) and must be kept behind the shared logic so behavior stays identical.
- Any platform-only difference must be justified, documented in `CLAUDE.md`, and mirrored with an equivalent option on the other platform where possible.
- New features are designed and tested for both platforms together; a feature is not considered done until it works the same on Windows and Linux.
- Pin the Rust toolchain in the repo (e.g. `rust-toolchain.toml`) so Windows and Linux builds compile against the same compiler — an anti-drift measure consistent with this rule.
- Line-ending policy (decided): write **CRLF** in any `.ini` or config files the app creates or edits, on both platforms. These file formats originate from Windows-default mod tooling, so mirroring that convention is safest; reading must accept LF or CRLF. Same bytes on both platforms. The app’s own settings and managed snapshots already use CRLF.
- The release checklist includes verifying parity between the two builds.

## 1. Project status

- v0.8.0 shipped the inventory-only refocus and rename at `56d5ca0`. v0.9.0 adds exact-star search, category controls, filtered export, and visible dump source paths.
- The tree includes Refresh-triggered import, Steam discovery and manual source selection, synthetic fixtures, grouped Inventory and Characters tabs, saved filters, verified wiki links from a bundled catalog, and the refresh and resting brahmin assets.
- The application is **B for Item Search**. The desktop executable, Linux launcher, and launcher icon use `b-for-item-search-gui`. The terminal executable uses `b-for-item-search-tui`. Both clients share an instance lock per user profile. The Arch package is `b-for-item-search-git`.
- The existing Tauri identifier and managed snapshot metadata key preserve access to existing settings and imported dumps. Brahmin artwork and references to the sibling B for Brahmin project remain part of the branding.
- The release workflow, no-paid-services policy, and branding sources are documented in `CLAUDE.md`.

### Build and verification status

Recorded 2026-11-30. Build and runtime results are tracked separately.

| Surface | Completed | Still open |
|---|---|---|
| Linux GUI and TUI | Both release executables built and staged side by side. The TUI smoke test covered import, overwrite cancellation, JSON export, backup, removal, restore, About, and lock contention. | Native GUI smoke test for dialogs, animation, and GUI/TUI lock handoff in both launch orders. |
| Arch / CachyOS | A local-source `makepkg` run confirmed both suffixed executables and the GUI desktop entry. | Rebuild the release candidate and smoke-test the installed package. |
| Windows x64 | The default Make build produced separate GUI and TUI NSIS installers. Both payloads were inspected. | Native install, upgrade, launch, locking, dialogs, and uninstall checks. |
| Debian amd64 / Fedora x86-64 | Recipes added. Metadata and Debian Make dry runs checked. | First native package builds and install smoke tests. |
| Shared checks | `make lint test` passed with 36 tests passing and one real-dump smoke test ignored. | Run the native parity checklist against the release candidate. |

The working tree uses one shared Rust implementation for search, categories, quantity totals, sorting, and CSV/JSON/TXT export. The desktop and terminal keep their own presentation and input. Ratatui is at 0.30.2, Crossterm 0.29.0, and patched `lru` 0.18.5. The desktop uses Tauri 2.13.0.

## 1a. Git workflow: commits, pushes, PRs, and versioning

### Commit discipline

- Commit sensibly: one logical commit per major feature or coherent change unit. Never mix an unrelated fix into a feature commit.
- Split large features into a sensible series: e.g. detection port → tests → import function → UI wiring → docs, each its own commit, each leaving the tree in a working state (`cargo test` passes).
- Use Conventional Commits style so history and changelogs stay readable: `feat:`, `fix:`, `test:`, `docs:`, `refactor:`, `chore:`, e.g. `feat(import): refresh-triggered Invent-O-Matic import`.
- Never commit generated/local artifacts: dumps, `target/`, test outputs, secrets. Keep `.gitignore` current.
- Commit messages state the what and why in the body where the why is not obvious (security constraints, platform quirks).

### Push and PR workflow

- Work happens on `development`; push incrementally as work completes rather than batching everything to the end.
- Open a PR to `main` per major feature (matching the milestone steps in section 10), not one giant PR covering several features. The user merges.
- PR description: what changed, how it was tested, platform-parity notes, and which checklist items from section 9 were run.
- Keep `development` synced with `main` after each merge before starting the next feature.
- Documentation updates (`CLAUDE.md`, README, F1 help, man page) accompany the feature commit(s) they belong to, not a pile-up at the end.

### Versioning (decided: SemVer)

- Follow SemVer: major for breaking changes (schema/import-format incompatibility, removed features), minor for new features, patch for fixes. While the version is 0.x, breaking changes ship as a minor-numbered release.
- **One version bump per merge to `main`.** Bump the version as part of the feature's final commit before opening its PR — never merge a feature with a stale version. When two workstreams land in one PR (e.g. the import feature plus the brahmin animation assets riding along), a single bump covers both; a separate branding PR, if ever split out, takes its own bump.
- Update all version locations together in one commit (`tauri.conf.json`, `Cargo.toml`/`Cargo.lock`, Arch `pkgver`, Debian changelog, RPM spec, and man page); verify the full list with a grep at the first bump and record it in `CLAUDE.md`.
- First-bump audit: grep the repo for the old version string to catch strays — man pages and desktop entries commonly carry version references and are easy to miss. Whatever the grep finds becomes the canonical list recorded in `CLAUDE.md`, so every later bump is mechanical.
- Arch PKGBUILD: set `pkgrel=1` whenever `pkgver` changes; increment `pkgrel` only when the packaging recipe changes without a version change. Never leave a stale `pkgrel` from a previous version.
- Tag each merged release on `main` (`vX.Y.Z`) and add a matching `CHANGELOG.md` entry in the same push.
- Plan/documentation-only changes do not trigger a bump; bumps happen with feature work.

## 1b. Animated two-headed brahmin branding

### Concept

- The app's offline nature is part of its charm — lean into it with original animated two-headed brahmin (mutant pack cow) artwork, in the project's existing brand style (`b-for-brahmin-branding`).
- All assets are original work bundled with the app. No network fetches for art, no third-party assets with unclear licenses, no runtime downloads. Fully functional offline, per the app's ethos.

### Asset ideas (prioritized)

1. **Loading/refresh animation** — a two-headed brahmin plodding along while the app reads/validates a dump; the natural companion to the Refresh-triggered import (nice touch: brief animation on successful import).
2. **Splash / startup moment** — a short, tasteful idle animation when the app opens (a glance from head one to head two, tail flick); skippable and short.
3. **Empty states** — a resting brahmin for "no characters imported yet" and "nothing found for this filter", each with a short ambient loop.
4. **Import status** — small animations for success/error states; pairs with the import toast and the collision dialog.
5. **About/help dialog** — looping idle animation in the about box.
6. Desktop/app icon stays static (icons are PNG/ICO per platform), but a matching illustrated style keeps the set coherent.

### Technical requirements

- **Vector-first**: draw as SVG, animate via CSS in the Tauri webview where possible; use SMIL/Lottie only if CSS cannot express the motion. Keep the pipeline: SVG source → CSS/JS-animated in webview, so animations stay crisp at any DPI and file sizes stay tiny.
- Bundle everything under the existing assets/branding area; record asset sources/tools in `CLAUDE.md` so originals are recoverable.
- Total animation weight budget: keep the whole animated set small (target well under ~1 MB combined) so the app stays lightweight.
- **Reduced motion**: respect OS-level "reduce motion"/accessibility preferences — animations degrade to static poses when enabled.
- **Frame/consistency**: pick a small frame budget (e.g. animations loop at modest frame rates, no jank on weak GPUs); idle loops must not visibly tick CPU when the window is unfocused or minimized — pause animations when not visible.
- **Parity (section 0)**: identical asset set, timings, and placement on Windows and Linux; no platform-only easter eggs.
- **Theme support**: light/dark variants where the UI has them; test legibility on both.
- Dismissible/optional: a setting to tone down or disable decorative animation without affecting function.

### Process

- Sketch the brahmin character sheet first (poses: walk, idle, glance, success, error) before animating anything.
- The desktop ships a walking header, a two-brahmin scene in About, resting motion in empty inventory and character views, and working and successful Refresh poses. Every scene shares the motion toggle and reduces to a static pose with system reduced motion.
- Each animation ships as its own commit (`feat(branding): ...`), with the asset sources in the same commit.
- Playful, not busy: animations should never compete with data readability — UI is the point, brahmin is the seasoning.

## 1c. Refocus: inventory-only app (rollback) — decided

- **Decision (2026-11-29):** B for Item Search focuses on inventory viewing and dump import.
- The Better Inventory, Improved Pipboy Stats, and Improved Workbench editors and their supporting code were removed in `59b8d17`. The unfinished Invent-O-Matic Pipboy editor is absent from the tree.
- Existing mod configuration files and `*.bak-*` backups belong to the user and must be preserved.
- The v0.8.0 changelog records the refocus and rename.

## 2. Auto-import Invent-O-Matic dumps

### Goal

Implemented in `src-tauri/src/steam.rs`, `import.rs`, `commands.rs`, `settings.rs`, and `ui/app.js`. Current storage uses managed snapshot files and app settings. Merge and hands-on platform checks remain follow-ups.

When the user presses **Refresh**, detect and import the current Invent-O-Matic dump. Avoid a continuously running watcher and unnecessary background CPU activity.

### Verified findings

- Current dump: `<Fallout76 install>/Data/itemsmod.ini`, Invent-O-Matic-Extractor v3.01, written by SFE.
- Verified Linux path: `~/.steam/steam/steamapps/common/Fallout76/Data/itemsmod.ini`.
- Older dump: `<install>/itemsmod.ini` in the game root, v2.81 from August. Mod configuration loads from `../inventOmaticStashConfig.json` relative to the SWF, i.e. `Data/`.
- **Dump selection rule (decided)**: when both candidate files exist, import from the file with the newest valid mtime; if mtimes tie, are missing, or only one exists, prefer the `Data/` copy. Never import from a file that fails validation when the other candidate is valid.
- Original game detection reference in the sibling project `~/work/b_for_brahmin/src/autodetect.py`:
  - Steam app ID: `1151340`
  - Steam roots and libraries from `steamapps/libraryfolders.vdf`
  - Executable: `<lib>/steamapps/common/Fallout76/Fallout76.exe`
  - Proton prefix: `compatdata/1151340`
- Candidate Steam roots:
  - Linux: `~/.steam/steam`, `~/.local/share/Steam`, Flatpak `~/.var/app/com.valvesoftware.Steam/.local/share/Steam`
  - Windows: registry `HKCU\Software\Valve\Steam\SteamPath`, or `C:\Program Files (x86)\Steam`
  - Search all libraries listed in `libraryfolders.vdf`.
- Xbox/Microsoft Store installs are not covered by auto-detection; retain the manual file picker — with the same picker behavior and UI on both platforms (parity rule, section 0).

### Sources and references

- Invent-O-Matic Stash source (ActionScript/Scaleform, by MsZelia): https://github.com/MsZelia/Invent-O-Matic-Stash
  - `InventOmaticStash/scripts/extractors/` — extractor source that writes the dump (`BaseItemExtractor.as`, `ItemExtractor.as`, `CustomFormatExtractor.as`, `CustomFormatConvertExtractor.as`, `GameApiDataExtractor.as`, `VendorPriceCheckExtractor.as`). Use this as the authoritative dump-format reference for the importer and for building test fixtures.
  - `InventOmaticStash/scripts/InventOmaticConfig.as`, `ItemTypes.as`, `ItemWorker.as` — config handling and item-type logic; useful for validation rules and known item-type values.
  - `Config/` — default config files; useful for fixtures.
- InventOMatic-Parser (Python parser for the dump, by MsZelia): https://github.com/MsZelia/InventOMatic-Parser — a third-party decode of the same `itemsmod.ini`; reference for parsing behavior alongside the extractor source.
- SFE scripting framework the extractor depends on: https://github.com/keretus/sfe (context for how the SWF writes the dump).
- Nexus pages: Invent O Matic Stash https://www.nexusmods.com/fallout76/mods/698 · Stash (Unofficial) https://www.nexusmods.com/fallout76/mods/2335 · Stash Patched 2024 https://www.nexusmods.com/fallout76/mods/2843 · Stash Parser https://www.nexusmods.com/fallout76/mods/2285 · SFE https://www.nexusmods.com/fallout76/mods/287
- The extractor/stash SWF itself is distributed via Nexus; no separate extractor repo was found beyond the Stash repo above.

### Import behavior

- Trigger policy (decided): imports happen **only when the user presses Refresh**. No startup import check — this further limits I/O. Auto-detection resolves *where* to read; the user decides *when*.
- Detect the dump on Windows and Linux/Steam/Proton, with identical import behavior and options on both platforms.
- Keep a manual **Pick file** fallback, identical on both platforms.
- On **Refresh**, check the detected file; do not run a continuous watcher.
- Read the character name from the dump (`characterInventories.<name>`, `CharacterInfoData.name` / `level`).
- Import automatically without a confirmation dialog (except where "Destructive-action confirmations" below requires one).
- Show a brief notice, for example: `Saved CRiMSOR's dump (Lv 722)`, and refresh the inventory view.
- If the file is incomplete or still changing, retry/decline the import safely rather than importing partial data (e.g. re-stat the file after a short delay; if size/mtime changed mid-read, treat as incomplete and decline).
- Skip import when the content hash matches the saved copy for that character.
- Save the source file's mtime and size alongside the content hash, so an unchanged large dump can be skipped without re-reading.
- Write `<dumps folder>/<CharacterName>.ini` atomically using a temporary file and rename; replace that character's previous dump.
- Snapshot policy (decided): keep only the latest dump per character; importing one character's dump replaces only that character's data and never touches other characters. Other characters keep their last-imported data until they are themselves refreshed (see section 6).
- Character identity (decided): character names are matched **case-insensitively on both platforms**. `CRiMSOR` and `crimsor` are the same character everywhere; a case-only difference is a collision handled by the same-name dialog, never a silently created second character. This keeps dumps directories portable between platforms under the parity rule.
- Sanitize names: remove `\\ / : * ? " < > |` and control characters; trim trailing dots/spaces; protect Windows reserved names (`CON`, `NUL`, `COM1`…). Apply the same sanitization on Linux so stored filenames and behavior match across platforms.

### Validation limits (decided defaults — centralize in one module, tune later)

- Maximum dump file size: **20 MiB** (generous for known dump sizes; enforced before reading).
- Maximum character-name length (post-sanitization): **64 bytes**, consistent with the `MAX_PATH` budget for dumps-directory + filename.
- Maximum JSON nesting depth: **64**. Maximum single string length: **16 KiB**. Maximum array length: **100,000** items. Maximum total parsed items: **200,000**.
- Numeric fields: reject values outside the plausible domain for their field type (levels, quantities, weights); define per-field bounds when deriving the schema from the extractor source, with a generic fallback bound (reject > 2^31-1 for counts).
- These limits reject on violation with a specific error message (section 8), never truncate-and-accept.

### Same-name collisions (decided)

- When an import targets a character name that already exists as a distinct record — including case-only differences — show a confirmation dialog instead of failing silently or overwriting blindly.
- Dialog options: **Overwrite** (replace the existing character's data with the new dump), **Merge** (reconcile the new items into the existing character's inventory), and **Cancel** (leave everything unchanged).
- Merge may be more complex (quantity reconciliation, duplicate handling); it is acceptable to ship Overwrite/Cancel first and add Merge in a follow-up, documented as such.
- The dialog states both names/levels and the import date of the existing record so the user can decide with full information.

### Destructive-action confirmations (decided)

- The app always asks before doing anything destructive. Specifically:
  - Overwriting a character's existing data with an **empty** or otherwise suspicious dump (possible broken extractor output) requires explicit confirmation; the dialog explains what would be lost.
  - A normal, valid refresh of the same character stays silent (automatic), per the import behavior above.
  - Removing a character's data requires confirmation (see section 6).

### Security and integrity requirements

- Treat imported files as untrusted input.
- Reject symlinks for the watched/selected source and destination paths; never follow a destination symlink.
- Validate JSON syntax, expected structure, required fields, field types, and the limits in "Validation limits" before import.
- Handle missing, extra, duplicate, malformed, and unexpectedly nested fields safely.
- Protect against integer overflow, extreme nesting, oversized strings/arrays, and resource-exhaustion inputs.
- Reject path traversal and ensure writes remain inside the chosen dumps directory.
- The webview must never provide an arbitrary write path; resolve and validate paths in Rust.
- Keep the source file read-only; write only sanitized character dump files inside the selected dumps directory.
- Add commands to `build.rs` `COMMANDS` and `capabilities/main.json` as required.
- Deliver import notices through a Tauri Channel or a `take_import_notices` command; avoid granting broad `core:event` permission unnecessarily.

## 3. Test fixtures and test coverage

### Existing synthetic fixtures

- Five fixtures, `test1.json` through `test5.json`, live under `tests/fixtures/` and are validated by the Rust test suite.
- Field names and structure must be derived from the extractor source (section 2, "Sources and references"), not guessed; if the extractor source shows fields this plan doesn't anticipate, follow the source and note it in the PR.
- Fixture acceptance criteria (each fixture must satisfy all of these to be "done"):
  - Parses cleanly with the validation rules in section 2 (all limits respected, all required fields present and correctly typed).
  - Each non-empty fixture contains at least three distinct categories (e.g. aid, weapons, armour) drawn from the extractor's known item types.
  - Has a distinct synthetic character name and level; item counts vary meaningfully between fixtures (e.g. one sparse ~20-item set, one dense multi-hundred-item set) so totals, sorting, and filtering are exercised.
  - `test5.json` is deliberately an **empty inventory** (valid structure, zero items) to test the destructive-confirmation flow for empty dumps.
- `tests/fixtures/README.md` documents each fixture's intended content (name, level, per-category counts) so test assertions and GUI checks can verify against known expectations rather than eyeballing.
- Keep fixtures synthetic; do not use real user inventory data unless explicitly needed.

### Import and storage test coverage

- Import a fake dump written in partial chunks; confirm it is not imported until complete and valid.
- Change the character name and confirm a separate character dump is created.
- Import a second character's dump and confirm the first character's data is untouched; refresh the first character and confirm only its data is replaced (snapshot policy, section 6).
- Test the same-name collision dialog: an exact name from a different source and a case-only difference (`CRiMSOR` vs `crimsor`) must both trigger it on both platforms. Check that a normal exact-name refresh from the same source proceeds automatically. Exercise Overwrite and Cancel, and add coverage for Merge when it ships.
- Test that no startup import occurs and imports happen only on Refresh.
- Test hostile names such as `../evil`, `CON`, and names containing control characters.
- Test each validation limit from section 2 (file size, nesting, string/array lengths, numeric bounds) with both a violating input and a just-within-bound input.
- Test missing fields, wrong types, invalid JSON, oversized files, excessive nesting, and extreme numeric values.
- Test duplicate items, empty inventories, and unknown item fields.
- Test repeated refreshes and unchanged-content imports.
- Test file modification during import and source/destination symlink attacks.
- Test backup/restore and any migrations introduced by future storage changes.
- Run the platform-sensitive tests (paths, sanitization, detection, CRLF output of written files) on both Windows and Linux to confirm identical results.

### Parity smoke test

- Maintain a short checklist or script enumerating the specific parity items — detection paths, name sanitization, collision dialog behavior, toast wording, picker behavior, CRLF output where files are written, animation assets identical on both platforms — and run through it on both platforms for each release, so parity is verified the same way every time rather than from memory.

## 4. Main inventory interface

The grouped Inventory tab, category controls, fixed order, search, character filtering, quantity sorting, subtotals, saved view state, and Characters tab are present in the tree. Keep checking keyboard navigation and window sizing on both platforms.

- Group inventory into clear sections/categories.
- Make each category section collapsible.
- Let the user select which categories are visible; for example, show only magazines and bobbleheads while other sections are hidden or collapsed.
- Sort categories in a fixed, deliberate order rather than alphabetically once grouping ships — players expect a familiar arrangement (e.g. Aid, Weapons, Armour), and it is cheaper to define before grouping is released. The concrete ordering should mirror the game's pip-boy conventions where possible.
- Move the inventory view into its own tab.
- Support searching across all characters and filtering by character/category.
- Add useful sorting and quantity totals (totals shown per category section header; sortable columns/list on name, quantity, category).
- Show each character's last-imported time and import status.
- Make empty states, loading states, and import errors understandable (empty/loading states use the brahmin animations from section 1b).
- Keep the layout usable at different window sizes and with keyboard navigation: verify at minimum 720p and ~1000px-wide windows, full keyboard traversal of tabs/lists/dialogs, and no clipped content.
- Persist UI state between sessions — collapsed categories, active tab, search filters — using the settings infrastructure built for import paths.
- All of the above options and behaviors must be the same on Windows and Linux (parity rule, section 0).

## 5. Item identification, wiki links, and images

Wiki links ship from the verified catalog in `src-tauri/src/wiki/`. The API and attribution findings are recorded in `CLAUDE.md`. Verified desktop links are marked next to item names. The desktop detail view shows holdings and can load local user-selected thumbnails on demand. Bundled or downloadable Fallout images still require verified file-level licenses and attribution. Wiki links always lead to the Fallout item page.

### Approach (decided: rules + overrides, deterministic links, images cached)

- Source (decided): the **Fallout Wiki** (Fandom, fallout.fandom.com) is the preferred target for item pages, images, and attribution. Before implementation, re-check its API and licensing/attribution terms in a browser (Fandom APIs change); record the API endpoint version and attribution wording in `CLAUDE.md`.
- Most useful items follow predictable name patterns, so links come from **deterministic name-mapping rules per category**, not a giant hand-built table and not runtime lookups:
  - `Plan: X` → wiki page for `X` (strip the `Plan:` prefix).
  - Ammo entries (e.g. `Bulk .308 Round`) → the corresponding ammo page.
  - Food/consumables and many mods carry plain names that usually match page titles directly.
- Each category rule lives in a small, versioned rules file bundled with the app; per-category rules only apply to items of that category (an item's category is already known from the dump).
- A small bundled **override table** handles the exceptions: renamed items, disambiguation pages, and cases where the rule would produce a wrong page. Overrides beat rules; rules beat nothing.
- If a rule or override produces no confident page, the item simply gets no link — never a guessed or dead link. Links are deterministic: the same inventory always produces the same links, offline or online.
- Network use is restricted to fetching the item **image** the first time a link is displayed, into the local cache (respecting the wiki's request limits — batch politely, fetch lazily/visible-first, never bulk-download on import). After caching, everything works offline.
- Cache lookup results (link resolutions) and images locally; support offline use of previously cached information. A manual refresh button re-fetches cached entries; no background polling.
- Store the Fallout 76 game version alongside cached metadata; item IDs/stats and pages shift between patches — a clean cache-invalidation trigger alongside the shipped-rule-file update cadence (rules ship with app releases).
- Make item names (and mod names where a reliable page exists) clickable; the UI must make "no link available" visually indistinguishable from "lookup failed" — both are simply not-a-link.
- Investigate displaying item images where the wiki provides stable image URLs and terms permit it; images are decorative enrichment, never required for the app to function.
- Respect the wiki's policies, attribution requirements, and request limits; avoid unnecessary repeated requests. Record attribution requirements in the README/About as needed.
- The link/image features ship identically on both platforms; if a platform cannot support part of it, that is a documented exception to justify, not a silent divergence.
- The data model must allow these link/metadata/image tables to be added later as additive migrations — the import PR (section 2) must not foreclose them, but builds none of this itself.

## 6. Character and data management

### Snapshot policy (decided)

Imported snapshots live in files with stable UUIDs, confirmed removal, and backup and restore. Restoring an archive opens a new folder. Manually copied dumps remain read-only. CSV, JSON, and TXT export support filtered results and selected rows in both clients.

- Keep only the latest dump per character. Importing a character's dump replaces that character's data only; no snapshot history is retained by default.
- Other characters' data is never touched or auto-deleted by an import: a character not played recently simply keeps its last-imported inventory until that character is refreshed again.
- Stale characters remain visible and clearly flagged (last-imported time, "data may be outdated" hint) rather than being purged.
- Removing a character's data is always a deliberate, confirmed user action; removal is never automatic, no matter how old the data is.
- A renamed character's old record coexists with the new one until the old one is manually removed (stable IDs keep this unambiguous).
- Possible future opt-in feature: retaining periodic snapshots for rollback/comparison. Not in scope for the initial implementation.

### Character and data management

- Keep character records distinct from filenames; use a stable internal identifier (e.g. an app-generated UUID assigned at first import) — this is a build decision, not a user choice.
- Track import date/time, source, and content hash (plus source mtime/size for the fast-path skip).
- Detect stale dumps and explain which data is being displayed; per the snapshot policy, staleness never triggers deletion.
- Allow removing a character's local imported data without deleting the original source dump; removal requires explicit confirmation (section 2, destructive-action confirmations).
- Back up managed snapshot files and restore into a fresh folder.
- CSV, JSON, and TXT exports support matching results or the selected subset, and report their save destination. CSV includes a spreadsheet header row.
- Snapshot archives, identifiers, hashes, and export formats must be compatible across platforms so a dump directory or database moved between Windows and Linux keeps working.

## 7. Architecture and maintainability

- Keep file parsing, validation, snapshot storage, wiki lookup, and UI presentation separated. Both clients use the same inventory query and export modules.
- Version snapshot metadata and backup formats. Provide migrations when formats change.
- Use a clear, documented data model for characters, inventory entries, item metadata, wiki links, and cached images.
- Avoid unnecessary dependencies; prefer solutions that work offline and do not require paid services. Adding a crate/dependency requires a one-line justification in the PR description.
- Keep platform-specific file detection isolated from shared import logic; shared logic owns behavior, platform code owns only paths and access details (see parity rule, section 0).
- Pin the Rust toolchain via `rust-toolchain.toml` so both platforms build with the same compiler.
- When adding a feature, check both platform code paths in the same change so neither build gains an option the other lacks.
- Document important assumptions, format/version changes, and any justified platform differences in `CLAUDE.md` or the relevant developer documentation.
- Start and maintain `CHANGELOG.md`; note notable changes per release while the history is still short.

## 8. Diagnostics and user feedback

About includes build and memory details, diagnostic log copy, system info copy, and opt-in validation details. The terminal build exposes equivalent reports.

- Provide useful error messages for detection, parsing, import, and storage failures.
- Add a diagnostic log that can help troubleshoot problems without recording unnecessary personal data or full inventory contents by default. Log categories (detection, validation, import, storage) with per-entry timestamps and error kinds; no item names, no inventory contents, no character data in the default log. Retention uses two local segments of up to 128 KiB each.
- Include an easy way to copy diagnostic details for bug reports.
- Add a "copy system info" action that includes OS, Steam flavor, detected install path, and dump file size — bug reports for a two-platform app depend on this.
- Offer a verbose-import mode that logs the validation failure reason (which field, what type was expected) so users can fix broken dumps without the app logging their inventory.
- Make errors actionable: explain what failed and what the user can try next.
- Diagnostics and logs must work the same way on both platforms, with platform-appropriate paths only where unavoidable.

## 9. Documentation and release checklist

Update these together when import behavior or security changes:

- `docs/b-for-item-search.1`
- F1 help `<dialog>` in `ui/index.html`
- README, including the security section: the app only writes approved files inside the selected destination, and asks before destructive actions
- `CLAUDE.md` security model and development notes, including the cross-platform parity rule, the decided policies (import trigger, snapshot, collisions, confirmations, CRLF, SemVer, wiki-link approach, inventory-only scope), the git workflow (section 1a), and animation asset sources (section 1b)
- `CHANGELOG.md`

Before merging:

- Run `make lint test`.
- Run `make` from Linux to build both Linux executables and both Windows installers. The individual targets are `linux-gui`, `linux-tui`, `win-gui`, and `win-tui`.
- Run `makepkg` and verify both executables and the desktop entry in the Arch package. Verify the Debian and Fedora RPM recipes on native x86-64 builders before publishing those packages.
- Run the desktop and terminal smoke checklist in `CLAUDE.md` on Arch Linux and native Windows. Verify both startup-lock launch orders, native file dialogs, animation preferences, and terminal input. Record native runtime results separately from cross-build results.
- Run through the parity smoke test (section 3) on both platforms: same options, same UI, same behavior, including CRLF output where files are written and identical animation assets; document any justified exception.
- Verify manual file selection and auto-detection fallback behavior.
- Verify imports occur only on Refresh and no unexpected file writes occur.
- Check version was bumped and every version location matches (grep, per section 1a).
- Update `CHANGELOG.md` entries for the release.
- Commit history is clean per section 1a: sensible per-feature commits, no stray artifacts.
- Commit on `development` and open a PR to `main` for the user to merge; tag `vX.Y.Z` on `main` after merge.

## 10. Remaining implementation order

1. Finish native GUI and TUI parity checks on Linux and Windows. Test the Windows installers, file dialogs, motion preferences, and switching between clients.
2. Verify the Debian and Fedora recipes on native package builders before publishing those packages.
3. Add lazy wiki image caching after verifying file-level licensing and attribution. Keep the bundled link catalog available offline.

The header, About, empty views, and Refresh feedback use the bundled animated brahmin. Startup and error-specific poses remain ideas for later artwork. Merge reconciliation stays open under section 11.

## 11. Open questions / decisions to confirm

> **Agent instruction:** for each item below, the affected feature is deferred until the user answers. Proposing a concrete recommendation in a PR description is welcome; guessing is not.

- Merge semantics for the same-name collision dialog: exact reconciliation rules (quantities, duplicates, categories) — define when Merge is implemented. Until then, ship Overwrite/Cancel only.
- Brahmin art style details (color palette matching existing branding, level of anthropomorphism, animation durations) — settle at the character-sheet sketch step in section 1b.
