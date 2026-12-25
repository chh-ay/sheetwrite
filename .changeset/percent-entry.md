---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

A number typed over a cell in a percent format is a percentage, as in Excel: `7` is 7%, where it was 700%. The editor adds the `%` behind the caret with the first digit, so you see it before Enter. `0.5` is 0.5%, and `.5` stays 50%, also as in Excel. A pasted `7`, or one typed after F2 or in the formula bar, still means 700%.

In a cell with a number format, `1/2%` is read as half a percent. F2 shows `7%` for every percent format, such as `0%;;`.
