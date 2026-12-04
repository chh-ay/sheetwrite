---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
"@sheetwrite/wasm": minor
---

Typing the name of another item of the same field over a pivot item's label moves that item there, as in Excel, and the field keeps the order as `PivotFieldSettings.itemOrder` until a sort replaces it. XLSX files keep the order as Excel's manual item order, which import now reads instead of keeping such pivots as opaque parts. Expand, or a double-click, on an item of the innermost field opens Excel's Show Detail dialog, which adds the chosen field as the innermost field, shown under that item only.
