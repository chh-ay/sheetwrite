---
id: pivot-xlsx-calculations
issue: "#1475"
input: "`test/fixtures/excel-checks/pivot-xlsx-calculations-sheetwrite-export.xlsx`"
result: "`pivot-xlsx-calculations-excel.xlsx`"
---

# PivotTable grouping, Show Values As, calculated fields and sort by value in XLSX (#1475)

ECMA-376 Part 1 (18.10.1.3 `cacheField`, 18.10.1.6 `autoSortScope`, 18.10.1.22 `dataField`, 18.10.1.27 `fieldGroup`, 18.10.1.28 `discretePr`, 18.10.1.36 `groupItems`, 18.10.1.78 `rangePr`) and [MS-XLSX] (`CT_DataField`, `ST_PivotShowAs`) describe the XML, but not these points of how Excel reads it:

- a date or number grouping in a cache field of its own (`databaseField="0"`, `fieldGroup base`) whose source field stays ungrouped, which Sheetwrite writes when a pivot also uses the source field itself, or names the grouping differently;
- `baseItem` and the `x` of a `pivotArea` reference as the position of the item in its pivot field. Sheetwrite writes each field's shared items in the order of its pivot field's items, so the two indexes agree in its files; Excel's own files list shared items in source order;
- a calculated field's `formula` without a leading `=`;
- the item text of grouped fields (`Jan`, `Qtr1`, `2026`, `<1/5/2026`, `2-3`), which Sheetwrite writes in English.

Sheet `Sales` holds A1:C6: `Date`, `Region`, `Units`; 1/5/2026, East, 3; 2/10/2026, West, 5; 3/20/2026, East, 2; 7/4/2027, North, 7; 11/30/2027, West, 4. Sheet `Report` holds six PivotTables over it. The file holds no PivotTable values: each cache has `refreshOnLoad`, so Excel builds them when it opens the file.

1. Open the file. Write down whether Excel shows a repair message or a PivotTable error.
2. On `Report`, write down the cells of each PivotTable, row by row.
3. For `Months and years`, select a month and open **PivotTable Analyze › Group Field**. Write down what the Grouping dialog selects. For `Coasts and ranges`, do the same on a range of `Units range`.
4. For `Show Values As`, open **Value Field Settings › Show Values As** for each value field. Write down the calculation, base field and base item.
5. Open **PivotTable Analyze › Fields, Items & Sets › Calculated Field**, select `Double units` and write down its formula.
6. For `Sorted by value`, open **Sort › More Sort Options** on Region and write down what it sorts by.
7. Save as `pivot-xlsx-calculations-excel.xlsx`.

Expected:

- No repair message and no error.
- `Months and years` (A3): Row Labels, Sum of Units; 2026, 10; Jan, 3; Feb, 5; Mar, 2; 2027, 11; Jul, 7; Nov, 4; Grand Total, 21. The Grouping dialog selects Months and Years.
- `Coasts and ranges` (H3): Sum of Units in the corner; columns 2-3, 4-5, 6-8 and Grand Total (the last range takes the end, 8); Coasts 5, 9, (blank), 14; North (blank), (blank), 7, 7; Grand Total 5, 9, 7, 21. The Grouping dialog starts at 0, ends at 8, by 2.
- `Show Values As` (A25): East 5, -4, 100.00%, 3, 23.81%; North 7, -2, 140.00%, 2, 33.33%; West 9, (blank), 128.57%, 1, 42.86%; Grand Total 21, then blank cells and 100.00%. The settings: Difference From, Region, West; % Of, Region, (previous); Rank Largest to Smallest, Region; % of Parent Row Total.
- `Calculated field` (H25): East 5, 10; North 7, 14; West 9, 18; Grand Total 21, 42. The formula is `=Units * 2`.
- `Sorted by value` (A47): columns 2026, 2027, Grand Total; North (blank), 7, 7; West 5, 4, 9; East 5, (blank), 5; Grand Total 10, 11, 21. Region sorts descending by Sum of Units in 2027.
- `Dates and months` (H47): Jan, 1/5/2026, Feb, 2/10/2026, Mar, 3/20/2026, Jul, 7/4/2027, Nov, 11/30/2027, each with its units (3, 5, 2, 7, 4), and Grand Total 21.
- After import, Sheetwrite reads each PivotTable of the saved file back as the definition it wrote.
