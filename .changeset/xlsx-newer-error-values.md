---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

XLSX export writes `#SPILL!`, `#CALC!` and `#GETTING_DATA` as Excel 365 saves them, so Excel opens the file without repairing it. A typed or calculated `#SPILL!` or `#CALC!` is written as `#VALUE!` with a rich value that holds the error, and for a formula, why it shows it: the size a blocked spill would cover and whether a merge, a table or the sheet's edge blocks it, why a `#CALC!` has no result, or that the error came from another cell. A typed `#GETTING_DATA` is written as `#N/A`. An error that a spill shows in the cells it covers is written as an error, not as text. The `xl/metadata.xml` part is built for each file, with dynamic arrays first and rich values second, as Excel writes it. Import reads Excel's rich `#SPILL!` and `#CALC!` back as those errors.
