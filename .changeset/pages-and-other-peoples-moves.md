---
"@sheetwrite/core": patch
---

On a sheet with a data source and `SyncCoordinator`:

- When someone else inserts, removes, moves, cuts or sorts rows or cells, a paged sheet asks again for the cells that moved. An answer that already contained the change could come before the grid heard of it, and the change was then applied twice.
- Rows that the server sends before it has your latest edit no longer put the old values back.
