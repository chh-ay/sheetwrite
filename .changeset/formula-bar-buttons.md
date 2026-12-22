---
"@sheetwrite/core": minor
---

The formula bar has Excel's Cancel, Enter and Insert Function buttons. Cancel drops the edit and Enter stores it without leaving the cell, for an edit in the cell or in the bar, so a phone without an Escape key can cancel an edit. Insert Function starts a formula and lists the functions. The name box has an arrow that lists the workbook's names and tables and goes to the one you choose.

The arrow at the end of the bar, or Ctrl+Shift+U, expands it to several lines, so a long formula shows whole. The function list always shows whole rows, and on a phone it no longer repeats the highlighted function's description above the list.

Pressing the Enter key in the formula bar now moves to the next cell, as in Excel; it stayed on the cell before.

The name box now has the role `combobox`, because it has a list. If your tests find it with `getByRole("textbox")`, look for `"combobox"` instead.

If you place the row yourself with `createNameBox` and `createFormulaBar`, the buttons and the arrow come with them; remove your own "fx" label. The text fields are now `piece.field`, and `piece.element` is the box around the field and its buttons:

```ts
const formulaBar = createFormulaBar(row, grid);
formulaBar.field.placeholder = "Select a cell"; // was formulaBar.element
```
