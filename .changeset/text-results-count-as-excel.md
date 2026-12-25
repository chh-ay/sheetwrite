---
"@sheetwrite/wasm": patch
---

Inside a formula, `REGEXREPLACE` can return a text that is longer than a cell holds, as in Excel: `=LEN(REGEXREPLACE("pp","p",REPT("a",20000)))` is 40,000. It was `#VALUE!`.
