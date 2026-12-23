---
"@sheetwrite/core": minor
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A cell of an XLSX file no longer takes the fill, font, borders, number format or alignment of its column when its own format has none, as in Excel. Black text on a cell without a fill, for example, was unreadable in a column with a black fill, and was saved like that. Styles have a new field for this, `ignoresColumn`: the cell shows nothing of its column's `cellStyle`.

The export warns when it writes a typed `#GETTING_DATA` as `#N/A`, because an XLSX file can't hold that error.
