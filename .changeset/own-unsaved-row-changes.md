---
"@sheetwrite/core": patch
---

On a sheet with a data source, rows land in the right place while the user's own inserted, removed or moved rows aren't saved yet:

- With `SyncCoordinator`, the grid asks `getRows` with the server's row numbers and shows the answer where those rows are now. Rows that were loaded before the save landed in the wrong place.
- While such a change is being sent, the grid asks for no rows, and asks again when the save is answered.
- Loading rows beside many unsaved cells is fast. It took minutes with 20,000 of them.
