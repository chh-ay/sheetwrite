---
"@sheetwrite/core": patch
"@sheetwrite/wasm": minor
---

Conditional formats color the cells that Excel colors. **Some sheets will look different:**

- **"Less than 50" and "equal to 0"** color blank cells, too, because a blank cell counts as 0.
- **"Greater than" a number** also colors texts, `TRUE` and `FALSE`, which come after all numbers.
- **"Equal to" a text** ignores upper and lower case.
- **"Contains"** knows the wildcards `*` and `?`, and looks at the value of a cell, not at what it shows. In a cell with the date 2026-02-12, it finds `46` (from the number 46065) and not `2026`.
- **"Duplicate values"** counts as `COUNTIF` does: the number 5 and the text "5" are duplicates, and so are `ß` and `ss`. Two equal errors are duplicates, too, and a formula that gives `""` is one if the range has blank cells. Unlike in `COUNTIF`, a text such as `>1` is only that text.
- **"No blanks"** colors errors, too.
- One format that can't be applied, such as one that compares with a text of 9,000 characters, no longer keeps the sheet from being drawn. It is left out with a warning in the console.

In an edit of `Workbook`, everyone can change or remove a protected range without a permission; its cells stay closed until then. The guide on validation and protection says so, too.

`CellStore` no longer has `setConditionalRules`, `openMerges` and `openNotes`, and `mergesOnTables` is gone. The engine's `Workbook` adds, changes and removes notes, links, merged cells, rules and conditional formats as edits. The grid doesn't use these edits yet.
