---
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A formula from an older Excel with a name for several cells gives the same result as in Excel. `=Prices`, with `Prices` as `A1:A5`, takes the cell in its own row, and `#VALUE!` in a row without one; before, it filled the cells below it or gave `#SPILL!`. Sheetwrite shows such a formula as Excel does, `=@Prices`. A name for an array such as `{1,2}` gives one value in the same way. `=SUM(Prices)`, array formulas and formulas that Excel marks as dynamic stay as they are.
