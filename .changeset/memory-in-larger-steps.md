---
"@sheetwrite/wasm": patch
---

Filling a wide sheet that has few cells no longer takes a minute or 850 MB. A sheet over 5,000,000 cells kept 4,096 rows of a column for its first cell; with more than 256 columns it now keeps fewer. The engine's memory also grows in larger steps, because JavaScriptCore can copy all of it each time.
