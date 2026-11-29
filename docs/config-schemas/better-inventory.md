# BetterInventoryConfig.json

The upstream [default file](https://github.com/MsZelia/BetterInventory/blob/main/Config/BetterInventoryConfig.json) is a JSON object. The [upstream loader](https://github.com/MsZelia/BetterInventory/blob/main/BetterInventory/scripts/BetterInventory.as) reads `../BetterInventoryConfig.json` relative to the SWF. The game copy is `Fallout76/Data/BetterInventoryConfig.json`. The editor opens an existing file from a detected Steam installation or through the native file picker.

| Field | Type | Upstream default |
| --- | --- | --- |
| `debug` | Boolean | `false` |
| `disableScrollWrap` | Boolean | `false` |
| `disableShiftHotkeys` | Boolean | `false` |
| `disableNumericalHotkeys` | Boolean | `false` |
| `disableCategoryWeight` | Boolean | `false` |

The editor exposes all five settings, including debug output. Missing editable toggles are shown at their upstream defaults. Unknown fields and settings outside the curated editor are preserved as JSON values. Non-boolean values in editable fields must be corrected outside the editor before saving. Every apply reviews an exact before-and-after preview, checks the current file against the loaded bytes, writes a timestamped backup, and saves with CRLF.
