---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
---

A file of the engine that comes from another version, for example out of a cache after an update, never runs with your engine. Before, such a file could join it, and formulas then showed wrong numbers or errors without any message. Or it was refused, and the formulas that need it stayed `#GETTING_DATA` for good.

Now it counts as a file that failed to load: Sheetwrite tries it again past the browser's cache. If the right file doesn't come, the grid emits `engine-family-error`, and `error.cause` names the file.
