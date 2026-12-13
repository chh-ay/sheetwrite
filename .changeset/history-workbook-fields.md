---
"@sheetwrite/core": patch
---

Version history keeps every workbook field. A checkpoint of a workbook with a data model, saved queries or linked workbooks could not be read back, so its versions failed to open or restore; a checkpoint now writes and reads the fields of one list that the snapshot type keeps complete. Restoring a workbook version also brings back its saved queries, and an undo puts back the current ones.
