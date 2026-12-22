---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

**Rows from a server:** after someone inserted rows and then sorted or cut cells across them, the changed cells counted as unsaved forever, even once the server had confirmed the edit. They stayed in memory and used up the limit for unsaved cells. They now count as saved.
