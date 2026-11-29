---
"@sheetwrite/core": patch
---

Every command in the sheet tab menu, the ribbon's menus and the AutoFilter dropdown now has its own glyph, so no label jumps left or right. The command icon sheet gains `renameSheet`, `hideSheet`, `unhideSheet` and `deleteSheet` (the sheet tab menu and its Unhide button), `insertColumns` and `deleteColumns` (Insert Columns Left and Right, Delete Sheet Columns), `autoFitRowHeight` and `autoFitColumnWidth`, `freezeTopRow`, `freezeFirstColumn` and `unfreezePanes` (Freeze Panes' options), `clearContents` and `deleteNote`; the context menu's column, AutoFit, Clear Contents and Delete Note rows use them too. The AutoFilter dropdown's sort and Clear Filter rows show `sortAsc`, `sortDesc` and `clearFilter`, and `config.icons` overrides apply there.

Menu commands take Excel's names. The sheet tab menu's Remove is now Delete (its accessible name "Delete <sheet> sheet") and Tab Color… is Tab Color. The context menu says Clear Contents, Format Cells…, Pick From Drop-down List…, New Note, Edit Note, Delete Note, Merge Cells, Unmerge Cells, Row Above, Row Below, Column Left, Column Right, Unhide, AutoFit Row Height, AutoFit Column Width, Filter by Selected Cell's Value, Reapply, Clear Filter and Show Field List (it was PivotTable Fields), and its built-in actions' default labels are title-cased to match (Delete Sheet Rows, Hide Rows, Unhide Columns, Sort View A to Z and so on). The ribbon's Delete menu says Delete Sheet Rows and Delete Sheet Columns.

The sheet tab menu and the Unhide list now use the menu ink, surface and line instead of the tab bar's tab text colour, which a grid takes from its theme's `headerFg` and so showed every row in the accent colour in themes whose header text is the accent.
