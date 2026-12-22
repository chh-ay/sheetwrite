---
"@sheetwrite/core": minor
---

Insert Function asks for a function and then for its arguments, as Excel's two dialogs do. The _fx_ button, the ribbon's Formulas tab, Shift+F3 and `grid.actions.insertFunction()` open it.

- The dialog finds a function by its name, by what it does ("rounds a number") or by category, and lists your custom functions too.
- **Function Arguments** is a side panel, so the sheet stays usable: click or drag over cells to fill the argument you are in. It shows each argument's value and the formula's result. On a phone, **Select cells** uncovers the sheet.

Every built-in function now has a sentence that says what it does. Formula help, Explain Formula and `listFunctions` showed only its group before ("Math and trigonometry function."); the group is in the new `category` field of `FormulaFunctionMetadata`, which custom functions can set as well.

Formulas › Insert Function was a menu of custom functions, shown only in a grid that has some. It is now always there and opens the dialog.
