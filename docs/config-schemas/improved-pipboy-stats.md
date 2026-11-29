# ImprovedPipboyStatsConfig.json

The [upstream loader](https://github.com/MsZelia/Improved-Pipboy-Stats/blob/main/newpipboy_statspage/scripts/ImprovedPipboyStatsConfig.as) opens `../ImprovedPipboyStatsConfig.json` relative to the SWF. The game copy is under `Fallout76/Data/`. The [shipped configuration](https://github.com/MsZelia/Improved-Pipboy-Stats/blob/main/Config/ImprovedPipboyStatsConfig.json) is a JSON object with comments.

| Field | Type | Default |
| --- | --- | --- |
| `EnableHotkeyTabChanges` | Boolean | `true` |
| `CurrentlyText` | String | Newline followed by `Currently:` |
| `HideOtherFromEffectsTab` | List of strings | Empty list |
| `HidePerks` | List of strings | Empty list |
| `MapPerkNames` | Object with string values | Shipped alias table, empty when absent |
| `CurveDataHeaders` | Object with string values | Shipped header table, empty when absent |
| `CurveDataDirectories` | Object with lists of strings | Shipped path table, empty when absent |

The editor exposes all seven fields. Restore available defaults resets the hotkey toggle, heading, and hide lists. Existing mapping tables remain as entered because their shipped contents are version-specific. The loader matches hide-list entries case-insensitively. The editor preserves unopened fields and comments outside edited values, including annotations and disabled examples in the curve-table configuration. Apply uses the same preview, backup, external-change check, and CRLF output as Better Inventory.
