---
id: default-font-metrics
issue: "#1500"
input: "none; set the Normal style's font in a new workbook"
result: "default-font-<font>.xlsx, one per font of the table"
---

# Column widths and row height of the workbook default font (#1500)

Excel counts column widths in characters of the default font's widest digit and derives the default row height from the default font, but Microsoft does not publish either for each font. Sheetwrite uses these values, at 96 DPI and 100% zoom:

| Default font | Digit width | Default row height |
|---|---|---|
| Calibri 11, Aptos Narrow 11 | 7 px | 15 (20 px) |
| Arial 10 | 7 px | 12.75 (17 px) |
| 等线 11 | 8 px | 14.25 (19 px) |
| 宋体 11 | 8 px | 13.5 (18 px) |

1. For each font of the table, in Excel at 100% zoom on a 96 DPI display, set **Home › Cell Styles › Normal › Modify › Font** to it in a new workbook. Type `x` in A1, set column B to width 9 and save as `default-font-<font>.xlsx`.
2. Record what Excel shows when you drag the right edge of column B (`9.00 (… pixels)`) and the bottom edge of row 2 (`… (… pixels)`).
3. Import each file in Sheetwrite. Expected: column B is as many pixels wide as Excel showed in step 2 (68 px with a 7 px digit, 77 px with an 8 px digit), and A1 shows `x` in the workbook's font.
4. Export the workbook from Sheetwrite and open it in Excel. Expected: column B still shows `9.00`, and `xl/worksheets/sheet1.xml` holds `<sheetFormatPr defaultRowHeight="…"/>` with the row height of the table.

Record each value that differs from the table, and attach the files.
