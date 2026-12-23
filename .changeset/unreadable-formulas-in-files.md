---
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

- A formula that nobody can read, such as `=ROW( ,1)`, no longer stops a workbook from being opened or saved as XLSX.
- `=A1:.B2:C3#` no longer stops the saving either: XLSX export writes it as Excel spells it. In a chain of ranges, the `#` belongs to the last pair, so `=A1:B2:C3:D4#` is saved with the spill of `C3:D4`, not of `D4`.
