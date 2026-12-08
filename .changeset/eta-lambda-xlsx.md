---
"@sheetwrite/wasm": patch
---

XLSX export writes a function passed by its name, such as `SUM` in `=GROUPBY(A2:B9,C2:C9,SUM)` or `ABS` in `=MAP(A1:A3,ABS)`, as Excel stores it: `_xleta.SUM`. Excel showed `#NAME?` for these formulas before, because it read the bare name as an undefined name. Import reads `_xleta.` back as the plain name.

TRIMRANGE is written as `_xlfn.TRIMRANGE`, as Excel stores it, so Excel no longer shows `#NAME?` for it.
