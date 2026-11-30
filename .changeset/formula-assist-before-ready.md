---
"@sheetwrite/core": patch
"@sheetwrite/formula-assist": patch
---

Formula assist no longer loses a suggestion when you type before it has finished loading. A formula typed while the predictor was still loading showed nothing until the next key; it now shows its suggestion when the predictor arrives. An edit that started while the add-on was still counting the workbook's formulas could get no suggestion at all, because the formulas counted so far outweighed the neighboring cells; the workbook's formulas now propose nothing until the count is done. A suggester whose answer changes without a key calls the new `FormulaEdit.refresh()`, and the formula bar asks `suggest` again.
