---
"@sheetwrite/xlsx": minor
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

Saving an XLSX file keeps more, and its warnings say what to do.

- A workbook with more cell formats than Excel can open keeps 64,000 of them. The other cells keep only their number format and protection, or no format when there is no room for those, and a warning says so. Before, saving stopped with an error above 65,536 formats, and Excel repaired files above about 64,000.
- Conditional formats keep their number format when a file is saved.
- Opening a file with named cell styles, such as Good, gives a warning: the cells keep their look but no longer follow the style.
- A warning says in a sentence what was lost, and gives no internal names.
- The command `inspect --json` has `message`, a whole sentence, instead of `name` under `notRead`.
