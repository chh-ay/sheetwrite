---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Two spellings are the same name where they are in Excel. For tables, columns and defined names, `Maße` and `Masse` are one name now, and `µm` with the Greek letter is another name than with the micro sign. For sheets only the letter case is ignored. A sheet's name stays as it was typed, so a workbook with two sheets `Café`, one with `é` as two characters, keeps both.
