---
"@sheetwrite/core": patch
---

The grid repaints the cells a recalculation changes when no edit caused it: an engine family arriving (a pivot or a data-model pivot that waited for the pivot family, and the formulas that read it) or volatile functions recomputing. Before, a pivot whose family loaded after the first frame stayed blank, and a `GETPIVOTDATA` read showed its loading bar, until something else made the grid read its cells again.
