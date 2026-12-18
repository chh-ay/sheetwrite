---
"@sheetwrite/xlsx": patch
"@sheetwrite/core": patch
---

`EUROCONVERT` survives a round trip with Excel. An Excel file calls it through a link to the Euro Currency Tools add-in; import reads those calls as plain `EUROCONVERT` formulas, and export writes the add-in link back so Excel calculates them with the add-in loaded. `FILTERXML` no longer counts as a function that reads external data, so a formula that uses it on cell text stays live.
