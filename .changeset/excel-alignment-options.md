---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Excel's full alignment options. `CellStyle.align` adds Fill (`"fill"`, the text repeats across the cell), Justify (`"justify"`), Center Across Selection (`"centerAcrossSelection"`, centered over the empty cells to its right that share it, without a merge) and Distributed (`"distributed"`); `verticalAlign` adds `"justify"` and `"distributed"`; `indent` now also moves distributed text in from both edges. New `CellStyle.shrinkToFit` draws text wider than its cell in a smaller font, and `CellStyle.textRotation` turns text by an angle from -90 to 90 degrees or stacks its letters (`"vertical"`). The grid paints each of them, row and column auto-fit make room for turned text, and XLSX import and export keep them as `<alignment horizontal vertical indent shrinkToFit textRotation>`.

Format Cells › Alignment has Excel's layout: the full Horizontal and Vertical lists, Indent, Wrap text and Shrink to fit, and Orientation with Vertical Text, a dial and Degrees. Home › Alignment adds Decrease Indent, Increase Indent and the Orientation menu (Angle Counterclockwise, Angle Clockwise, Vertical Text, Rotate Text Up, Rotate Text Down, Format Cell Alignment), each with its own glyph. New `grid.actions.stepIndent(direction)` and `grid.actions.setTextRotation(rotation)`, and `grid.actions.formatCells({ tab })` opens the dialog on a tab.
