---
"@sheetwrite/core": minor
---

With rows from a data source, a cell can't be opened for editing before its value has arrived. Before, F2 and Enter on such a cell could empty it or store `#GETTING_DATA` in the place of its value.

- F2, a double click and your own cell editors wait for the value: a message beside the cell says that it is still loading. You can still type a new value over the cell, and store it once the value is there.
- The formula bar stays empty and locked until the value is there. If you built your own, lock it while the new `CellInputSnapshot.isLoading` is `true`.
- `toXlsxTable` and `toXlsxTableStream` reject with `incomplete-data` while rows of a paged sheet are missing, as `exportCsv` does. Before, the file had `#GETTING_DATA` in their place.
