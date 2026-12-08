---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": patch
---

**Visible change: a loading value is now `#GETTING_DATA`, Excel's name for it, in place of `#LOADING!`.** A formula whose engine family or datasource cells have not loaded yet has the value `#GETTING_DATA`: `getCell` returns it, `ERROR.TYPE` gives 8 for it, and the grid still paints the loading bar where its text would be. Code that compared a value with `"#LOADING!"` compares it with `"#GETTING_DATA"` now.

Typing `#SPILL!`, `#CALC!` or `#GETTING_DATA` into a cell, in any letter case, stores that error value, as Excel does: `ERROR.TYPE` gives 9, 14 and 8, and `CellErrorCode` names all three. A typed `#GETTING_DATA` shows its text, not the loading bar, and a screen reader reads it as written. A formula may contain `#GETTING_DATA`, while Excel refuses `=#SPILL!` and `=#CALC!` when they are entered, and so does the grid.

An error value too wide for its cell shows a run of `#`, as a number does and as Excel shows `#########` for `#GETTING_DATA` at the default column width. An error value no longer spills over empty cells beside it.
