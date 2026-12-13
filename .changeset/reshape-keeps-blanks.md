---
"@sheetwrite/wasm": patch
---

`HSTACK`, `VSTACK`, `TOCOL`, `TOROW`, `WRAPROWS`, `WRAPCOLS`, `EXPAND` and `SORTBY` keep a blank source cell (and a blank `pad_with`) blank inside their array, as Excel does. A spilled blank still shows 0, but a formula that reads the array sees the blank: `ISBLANK(INDEX(HSTACK(A1,B1),1,1))` is TRUE when A1 is empty, and `ARRAYTOTEXT` writes nothing for it, where both saw 0 before.
