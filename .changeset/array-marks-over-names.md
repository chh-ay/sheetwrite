---
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

A formula that calculates with a name for several cells keeps its result in Excel and when Sheetwrite opens the file again. `=SUM(Prices*2)`, with `Prices` as `A1:A5`, is saved as an array formula, as `=SUM(A1:A5*2)` already was; before, Excel took only one of the prices. The same goes for names of a `LET` inside another function, and for a `LAMBDA` that is called with several cells or gets them from `BYROW` or `BYCOL`, and for a name for an array: `=SUM(LARGE(Prices,Top))`, with `Top` as `{1,2}`, keeps both values. `=@Prices` is saved the way Excel writes it.
