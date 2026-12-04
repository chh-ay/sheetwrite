---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/formulas": minor
---

Pivot tables lay out like Excel's report layouts. `PivotDefinition.layout` adds `"outline"`; `subtotals` takes `"top"` or `"bottom"`, and a subtotal at the bottom reads "<item> Total" (also in tabular form, which said "Total"); `repeatLabels` and `blankRows` are Excel's Repeat All Item Labels and Blank Rows; `fields` holds each field's Field Settings (custom name, Subtotals Automatic or None, layout, subtotals at the top, repeated labels, a blank line after each item, a page break after each item); `valuesOnRows` and `valuesPosition` move Σ Values to the rows; `emptyCellText`, `errorText` and `compactIndent` are PivotTable Options' "For empty cells show", "For error values show" and "When in compact form indent row labels"; `showFieldHeaders`, `rowHeaderCaption` and `columnHeaderCaption` set the header captions; `itemNames` renames items and `collapsed` collapses them. A field in the Filters area shows as a report filter row above the report, with "(All)", its one item or "(Multiple Items)" and a dropdown to pick items. An empty item shows as "(blank)", listed last, and an outer column item labels only the first column of its block. An empty pivot reserves Excel's 18 × 3 placeholder box. `PivotResultView.pageRows` counts the report filter rows, which `headerRows` includes.
