---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Two spellings are the same name where they are in Excel. For tables, columns and defined names, `Maße` and `Masse` are one name now, and `µm` with the Greek letter is another name than with the micro sign. For sheets only the letter case is ignored. A sheet's name stays as it was typed, so a workbook with two sheets `Café`, one with `é` as two characters, keeps both.

`LET` takes names with letters of every script, as `LAMBDA` already did: `=LET(größe,2,größe+1)` gives 3. In both, only the letter case is ignored, so `größe` and `GRÖSSE` are two names there. A name in `LET` with a dot is refused, as in Excel.

Names can also contain the marks that some scripts need, for example `តម្លៃ`, `मूल्य` and Thai words with a tone mark. This holds for names in formulas, defined names and tables.
