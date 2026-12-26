---
"@sheetwrite/core": patch
---

In a sheet with a `datasource` and dense storage (the default), an edit that your server hadn't saved yet was lost when somebody looked at another sheet and came back, or inserted or deleted a row. The grid asked for all rows again, and the server's old values replaced the edit. Now it asks only for rows that it doesn't have.

So looking at another sheet or inserting a row no longer brings fresh rows from your server for those that are there. `refresh()` still asks again for rows that failed to load.
