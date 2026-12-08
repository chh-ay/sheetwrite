---
"@sheetwrite/core": patch
---

Conditional formats and cell drawing follow Excel:

- Picking a data bar from **Conditional Formatting › Data Bars** over cells that already have a data bar over exactly those cells replaces it, so Solid Fill after Gradient Fill leaves one data bar.
- **Clear Rules from Selected Cells** orders the remaining areas as Excel does: the rules over the same cells as a data bar or colour scale list a first area of one cell last, so A1:A8 without A2 applies to `A3:A8,A1`.
- An accounting underline under a number spans only the number; under text it still spans the cell.
- Below 40% zoom the grid draws no cell gridlines; the header separators stay.
- On a right-to-left sheet, a number with General alignment sits at the right of its cell, as text without letters sits at the left.
