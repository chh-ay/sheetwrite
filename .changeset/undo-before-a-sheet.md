---
"@sheetwrite/core": patch
---

Undo brings back a formula that names a sheet you hadn't added yet exactly as it was. When someone else renamed that sheet or inserted rows in it, `=Late!A1` came back as `=Final!A1` or `=Late!A2`.
