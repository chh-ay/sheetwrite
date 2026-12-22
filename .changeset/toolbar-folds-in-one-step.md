---
"@sheetwrite/core": patch
---

The toolbar decides in one step which commands move into "More commands". It measured the row again after each one, so a narrow toolbar laid the page out up to 90 times whenever it was built or resized.

`setConfig` keeps the toolbar when only settings change that it does not show: `contextMenu`, `tabs`, `paste`, `autoComplete` and `generateGetPivotData`. A component that writes such a setting inline no longer rebuilds the toolbar on every render.
