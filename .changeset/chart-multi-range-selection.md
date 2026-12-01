---
"@sheetwrite/core": patch
---

Insert › Chart builds the chart from every range of a multi-range selection, as Excel does. Ranges with the same rows are one table, their columns in selection order, so selecting Date, Units and Revenue apart gives Date as the categories and Units and Revenue as two series named by their headers; ranges with the same columns join by rows. Ranges that do not line up give their series one range after another. Before, only the first range was charted. A new chart also always shows where it is inserted: it goes beside the selection when it fits there in view, and otherwise moves inside the cells in view (next to the Chart panel), clear of the active cell where it can, instead of landing off screen. Where the cells in view are smaller than the chart, as on a phone, it shrinks to fit them at the same proportions, down to 160 px wide.
