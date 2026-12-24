---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Adding many notes, links, merged cells or protected ranges one after the other no longer gets slower with each one. A new merge or protected range runs only the array formulas again that it touches, not every formula of its sheet.
