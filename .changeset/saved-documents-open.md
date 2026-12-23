---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

**A saved document opens again as long as the memory has room for it.** Until now a workbook could grow past a size limit that was checked only when it was opened, so it was saved without a word and then refused. About 7,000,000 filled cells were enough (512 MiB of JSON), and people working together could reach the other limits sooner.

- `createGridFromSnapshot` and `SheetwriteStore.fromSnapshot` apply `maxSheets`, `maxMetadataEntries`, `maxSerializedBytes` and `maxFilledCells` only when you set them. If you open documents of people you don't know, set the ones you relied on. `validateWorkbookSnapshot` keeps its defaults.
- A document that needs more memory than is left is refused before it is opened, and the other open workbooks go on.
- After a sync conflict, the server's copy of the document is taken whatever its size. It was refused from 32 MiB on, about 430,000 cells.
- When a workbook with more than 25,000,000 filled cells opens, the grid's `data-problem` event says so with the new code `above-cell-limit`. Edits that add cells are refused until others are cleared.
- An XLSX file can have 25,000,000 filled cells instead of 4,194,304 cells (`maxCells`), and one with more is refused while it is read, not after.
