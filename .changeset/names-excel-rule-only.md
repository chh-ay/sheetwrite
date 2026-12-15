---
"@sheetwrite/core": minor
---

Documents and `setNamedRange` operations accept only names Excel accepts. The names Sheetwrite 0.7 also kept, such as `R`, `RC`, `R1C1` or a name past 255 characters, now fail validation with `invalid-value` at `namedRanges[i].name`. Rename such a name before loading the document, for example `R` to `R_`.
