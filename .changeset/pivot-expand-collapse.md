---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
"@sheetwrite/wasm": minor
---

Pivots expand and collapse their items as Excel's do: the +/- buttons before an outer item's label, a double-click on the label, and Expand/Collapse in the PivotTable menu (Expand, Collapse, Expand Entire Field, Collapse Entire Field, Collapse to and Expand to a field). `PivotDefinition.showExpandButtons: false` hides the buttons, and XLSX files keep it as `showDrill`. Typing over an item's label names the item, and over Row Labels, Column Labels or a field's caption renames it. Show Details, the PivotTable menu and Generate GetPivotData read every report layout. On a phone the field list opens only from Show Field List, so selecting a pivot cell leaves the sheet in view.
