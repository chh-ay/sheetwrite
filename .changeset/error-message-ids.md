---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": patch
"@sheetwrite/queries": patch
---

Errors that Sheetwrite writes now carry a stable `messageId`, such as `"addon-listed-twice"`, that names the exact failure; `SheetwriteError.toJSON()` includes it. The new errors reference in the docs lists every id with its English text. `code` and the English `message` are unchanged.
