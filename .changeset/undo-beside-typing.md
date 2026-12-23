---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

- Typing by other people is faster while you have many steps to undo, when it lands outside the cells you changed.
- When undo has to wait for a cell that someone else filled, the message names the first such cell from the top.
- The first download is about 2 KB smaller.
