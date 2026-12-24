---
"@sheetwrite/core": patch
---

Undo, redo and everyone else who has the workbook open get exactly what an edit changed. When an edit had one part that can't be made, such as a merge of a single cell, and also changed which of two overlapping array formulas gets the cells, that second part was missing: undo took a step too many, and other people could see the other array.
