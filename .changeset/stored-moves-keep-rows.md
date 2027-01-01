---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
---

Rows that haven't loaded yet no longer turn blank when a stored move or sort is made again after a reload. They fill in when their page arrives.

When somebody else's edit is refused after it has moved rows or columns, the sheet is now exactly as before: the right cells are still waiting for their page, and your own formulas keep their references instead of showing `#REF!`.
