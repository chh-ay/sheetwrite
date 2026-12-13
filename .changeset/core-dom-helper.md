---
"@sheetwrite/core": patch
---

The grid's menus, dialogs, panels, ribbon, sheet tabs and notes build their elements through one small internal helper instead of repeating `createElement` and attribute calls, so the core bundle is smaller. Nothing changes in what they show or how they behave.
