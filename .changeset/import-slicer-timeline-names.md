---
"@sheetwrite/wasm": patch
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A workbook with Excel slicers or timelines imports and opens again. Excel writes a defined name that holds `#N/A` for each slicer and timeline, such as `Slicer_Region`, and the engine refused it, so the whole workbook failed to load with `invalid named range`. Formulas and defined names now accept error constants such as `#N/A` and `#DIV/0!`, and the `Sheet1!#REF!` that Excel writes for a reference whose cells were deleted, as Excel does: `=#N/A` returns `#N/A` where it returned `#VALUE!` before, and a formula that uses such a name returns the error. XLSX import drops a defined name that a store would still refuse, such as `=Sheet1!Name`, with an `unsupported-feature` warning whose new `name` field names it and whose message gives the reason, and imports the rest of the workbook. `SheetwriteStore.fromSnapshot` still refuses a snapshot with such a name.
