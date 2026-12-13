---
"@sheetwrite/xlsx": minor
---

PivotTables that Excel made over its data model now import as live model pivots. Before, they stayed as Excel wrote them, and their output came in as plain values. Each field names a model column, either of a worksheet table or of a table only Excel's model holds. Each value is a model measure, or the summary behind an implicit measure such as `Sum of Amount`. Report filters and the manual filters of row and column fields become the items the pivot keeps. The pivot calculates in Sheetwrite, and export writes it back as a PivotTable over the model, which Excel opens and refreshes. A PivotTable that uses something that writing cannot carry stays as Excel wrote it, with a warning: calculated members, named sets, user hierarchies, slicers or timelines, subtotals, a layout other than compact, or formats.

A model pivot is also written with more of Excel's filters than before: a report filter that keeps several items, and a manual filter of a row or column field. Its implicit Average, Min, Max and Count values carry the data field `subtotal` Excel writes for them.
