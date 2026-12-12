---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

Workbooks that keep large parts of their source file, such as pictures or an Excel data model, open and save several times faster: with an 8 MB picture, opening takes about a sixth of the time and saving about a third. Committing a sort of a million rows is about 30 ms faster. Base64 text is now written, read and checked by the runtime's own `Uint8Array` methods where it has them (Chromium 140, Firefox 133, Safari 18.2, Node 25, Bun); older runtimes keep the previous code path.
