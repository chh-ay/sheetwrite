---
"@sheetwrite/wasm": patch
---

Internal: the dependency index builds and patches its range readers in named steps: the batch in place or by rebuilding the groups, then renumbering and inserting intervals; and the initial build's exact columns, range groups and per-sheet intervals. No behaviour changes.
