# ImprovedWorkbenchConfig.json

The [upstream loader](https://github.com/MsZelia/Improved-Workbench/blob/main/examinemenu/scripts/ImprovedWorkbench.as) opens `../ImprovedWorkbenchConfig.json` relative to the SWF. The game copy is under `Fallout76/Data/`. The [distributed configuration](https://github.com/MsZelia/Improved-Workbench/blob/main/Config/ImprovedWorkbenchConfig.json) provides the following defaults.

| Settings | Shape and defaults |
| --- | --- |
| Display, repair, and quantity switches | Booleans. `hideLoadMessage` defaults to false. Durability, both repair controls, the improved quantity menu, and both inventory counters default to true. |
| `defaultCraftAmount` | Whole number from 1 to 255, default 1. |
| `customRepairKitRepairHotkey`, `customWorkbenchRepairHotkey` | Numeric key codes. The distributed value is 0 for both. |
| `customCraftAmount` | An `enabled` switch defaults to false. Item and category maps pair case-insensitive regular-expression patterns with quantities. Source checks item patterns first and uses the first match; the distributed examples use quantity 255. |
| `legendaryModTrackingConfig` | An enabled switch defaults to true. The keep and block lists contain mod names. The distributed lists contain examples. |
| `autoUseRepairKit` | Switches for enabling repair and leaving the screen afterward, a durability percentage, and a millisecond delay. Defaults are false, true, 15, and 250 respectively. |
| `perkCardsConfig` | Enabled flag, text position and style, header, equipped filters, colors, formats, and perk-name lists. Disabled by default. |
| `uiConfig` | Enabled flag, visibility switches, and coordinates for individual interface elements. Disabled by default. |

The editor covers all fields in the distributed file, plus width adjustments for the two text fields supported by the loader. Internal debugging hooks absent from the distributed file are preserved as unknown fields. Layout offsets are signed numbers, text alignment is left, center, or right, and colors are 24-bit RGB. Collection defaults are version-specific, so **Restore available defaults** keeps the current example lists and rules.

The parser accepts comments. The editor retains unedited values, comments outside edited values, and unknown keys. The preview and timestamped backup show or retain the original file before CRLF output is applied.
