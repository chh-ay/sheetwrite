---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

An entry no longer stops the engine when it takes the last row away from an item of a pivot table over the data model. It happened when every value of the pivot is a measure and the pivot also has a "(blank)" item: the entry wasn't made, and the undo list was lost.
