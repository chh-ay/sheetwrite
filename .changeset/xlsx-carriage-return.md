---
"@sheetwrite/xlsx": patch
---

Carriage returns (`\r`) in cell text survive a trip through Excel. On export they are written as `_x000D_`, as Excel writes them; before, Excel read `a\r\nb` and `a\rb` as `a\nb`. On import, a line break that Excel saved as a raw `\r\n` reads as `\n`, following XML's line-end rules; before, `a\nb` came back as `a\r\nb` and `a\r\nb` as `a\r\r\nb`.
