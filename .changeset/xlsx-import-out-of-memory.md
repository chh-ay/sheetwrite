---
"@sheetwrite/core": patch
"@sheetwrite/wasm": patch
"@sheetwrite/xlsx": patch
---

Opening an `.xlsx` file that needs more memory than the engine has left is refused with a `resource-limit` error that says so. Open workbooks stay as they are, with their unsaved edits. Before, the open failed with an internal message, and later edits could fail too.
