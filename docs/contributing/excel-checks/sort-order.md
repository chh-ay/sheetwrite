---
id: sort-order
alias: 1
issue: "#353"
input: "`packages/xlsx/test/fixtures/excel-sort-order-input.xlsx`"
result: "`excel-sort-order-result.xlsx`"
---

# Sort order (#353)

The file holds the cases of the sort-order tests, one column each, on the sheets `Ascending` and `Descending`.

1. On sheet `Ascending`, for each column from A to I, select only its filled cells: A1:A4, B1:B3, C1:C44, D1:D4, E1:E5, F1:F2, G1:G3, H1:H3, I1:I8.
2. Select **Data › Sort**. If Excel asks, choose **Continue with the current selection**.
3. Clear **My data has headers**. Sort by that column, on **Cell Values**, **A to Z** (**Smallest to Largest**). If the **Sort Warning** asks about numbers stored as text, keep its default, **Sort numbers and numbers stored as text separately**: Sheetwrite sorts text digits as text.
4. Do steps 1 to 3 on sheet `Descending` with **Z to A** (**Largest to Smallest**).
5. Save as `excel-sort-order-result.xlsx`.

Expected: each column is in the order that `packages/wasm/src/sort_order_tests.rs` expects. Text compares without case, apostrophes and hyphens are skipped, errors come after `FALSE` and `TRUE`, and blank cells are last in both directions.
