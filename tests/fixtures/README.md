# Synthetic Invent-O-Matic fixtures

These are pretend inventories for trying the app. Keep them in a temporary folder so you can tell them apart from your real characters.

These dumps use fictional characters and items. Counts are raw entries across player inventory and stash, before grouping or summing item quantities.

| Fixture | Character | Level | Weapons | Armor | Aid |
|---|---|---:|---:|---:|---:|
| [test1.json](test1.json) | Aster | 22 | 7 | 7 | 7 |
| [test2.json](test2.json) | Birch | 77 | 18 | 18 | 18 |
| [test3.json](test3.json) | Cedar | 151 | 39 | 39 | 39 |
| [test4.json](test4.json) | Dogwood | 405 | 120 | 120 | 120 |
| [test5.json](test5.json) | Elm | 12 | 0 | 0 | 0 |

## Smoke-test scenarios

- Import Aster and Birch into a temporary snapshots folder. Refresh Aster unchanged, then with a changed copy. Check that the unchanged refresh skips the write, the changed refresh replaces the entire Aster snapshot, and Birch stays intact. Use a different source file for Aster to check that Cancel keeps the saved snapshot and Overwrite replaces it.
- Use Dogwood to exercise a larger comparison. Apply the same filters and row selection in both clients, then compare CSV, JSON, and TXT outputs.
- Open Elm to check an empty inventory. To exercise empty-replacement confirmation, make a temporary copy of a populated fixture and empty both arrays while keeping its character name and level.

Use fresh copies so the checked-in fixtures stay reproducible. Run `make test` from the repo root for the shared and terminal tests. See the [native parity checklist](../../CLAUDE.md#native-parity-smoke-test) for GUI and TUI checks.
