---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Find as you type stays fast on sheets with number formats. The engine compares a number in a number format by the text it shows (Look in: Values) or by the formula bar's text (Look in: Formulas), in its column's locale. It writes those texts when the find bar opens, along with every other number's text, so JavaScript no longer keeps a copy of them. The formatter loads with the engine's text family on the first search. Until that family arrives, a search reads the sheet in JavaScript, which follows the same rules.
