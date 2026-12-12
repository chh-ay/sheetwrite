---
"@sheetwrite/wasm": patch
---

Where a function takes only a reference (COUNTIF's and SUMIF's ranges, a database function's database, OFFSET's, ROW's and CELL's reference and the like), the engine refuses at entry what Excel refuses: an arithmetic, text or comparison operator even on a reference (`=COUNTIF(A1:A3+0,1)`, `=DSUM(-A1:B3,"Units",E1:E2)`), and a call of a function that never returns a reference (`=DSUM(SEQUENCE(3,2),"Units",E1:E2)`, `=COUNTIF(IFERROR(A1:A3,0),1)`). Calls that can return one stay accepted: IF, IFS, SWITCH, CHOOSE, INDEX, INDIRECT, OFFSET, XLOOKUP, TAKE, DROP, TRIMRANGE, REDUCE, LET and LAMBDA calls, with the reference operators. A formula of this kind already saved in a snapshot keeps its text and shows `#VALUE!`, and XLSX export writes its value with a `formula-loss` warning. XLSX import drops it and keeps the cell's saved value with the same warning, as Excel removes it when it repairs the file.
