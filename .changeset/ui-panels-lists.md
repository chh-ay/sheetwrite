---
"@sheetwrite/core": minor
---

Panels and dialogs share one list anatomy (`.sheetwrite-list`, `.sheetwrite-list-row`): a framed list of rows, each a leading icon or sample, a name over secondary text, and trailing controls. The Name Manager and the data model panel list their names, tables and relationships this way; a press on a row edits it, and its form opens inside the selected row. The PivotTable field list, Find All's results, Custom Lists and the other dialog lists, and the keyboard shortcuts table take the same frame, padding, dividers and selection tint. On a phone, rows are compact two-line rows at least a whole touch target tall: Find All shows each value over its cell and formula, and formula AutoComplete shows each function's description under its name. Hosts can restyle lists through `--sheetwrite-list-radius`, `--sheetwrite-list-row-height` and `--sheetwrite-list-selected-bg`.
