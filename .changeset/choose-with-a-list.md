---
"@sheetwrite/wasm": patch
---

`CHOOSEROWS` and `CHOOSECOLS` take every entry of a list, as in Excel: `=CHOOSECOLS(A:C,{1,3})` gives the first and the third column. They used only the first entry and gave a wrong result without an error.
