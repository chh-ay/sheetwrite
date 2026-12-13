---
"@sheetwrite/core": minor
---

View › Split divides the window into up to four panes that scroll on their own, as Excel's Split does. The bars go above and left of the active cell, or split the window into four equal panes from its top-left cell. Drag a bar to move it; drag it out of the cells or double-click it to remove it. The panes above and below a bar share columns, and those left and right of it share rows. A click makes a pane active: the active cell, the editor and the keyboard's scrolling go there, and selections, search matches and notes show in every pane. The wheel scrolls the pane under the pointer; on touch a split shows but its bars do not move, as in Excel's phone and tablet apps.

`grid.actions.toggleSplit()` runs the command, and `getCommandState("split")` reports it. Splitting and freezing are exclusive, as in Excel: Freeze Panes over a split freezes at the split. The split is `Sheet.split`, view state like the active cell: `exportSnapshot()` and XLSX export write each sheet's current split, including the bottom-right pane's first cell, and no undo step records it. A split's panes reuse the frozen-pane paint path, and the bars' code loads only when a sheet shows a split.
