---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Find as you type stays fast on sheets with number formats. The engine compares a number in a number format by the text it shows (Look in: Values) or by the formula bar's text (Look in: Formulas), in its column's locale. It writes those texts while the find bar is open, formatted columns first and in steps that fit a frame, so JavaScript no longer keeps a copy of them. A search that needs a formatted column before its texts are written writes them once, and later keystrokes read them. A query holding a character a column's format can't show skips that column. The formatter loads with the engine's text family on the first search. Until that family arrives, a search reads the sheet in JavaScript, which follows the same rules.
