---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

XLSX export marks the formulas that Excel calculates every time it calculates as Excel saves them, `ca="1"`, with `aca="1"` too on a dynamic array: volatile formulas (`NOW`, `TODAY`, `RAND`, `RANDBETWEEN`, `OFFSET`, `INDIRECT`, `CELL` and `INFO`, nested too), circular references, blocked spills, and every formula that reads one of them. The engine finds them in one walk of the dependency graph.
