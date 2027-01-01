---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

A protected range stays whole when single cells move. A cut, or cells inserted or deleted with the others shifted, takes a protected range along only when all of it moves. Otherwise the range stays where it is:

- **Cells cut out of it** are open at their new place, and the old place stays protected.
- **Cells pasted into it** by a cut are protected there. Undoing that cut needs the permission for the range.
- **Cells inserted or deleted above it** in only some of its columns no longer shift its protection in those columns.

Inserted, deleted and moved rows and columns still take the protection of their cells along.
