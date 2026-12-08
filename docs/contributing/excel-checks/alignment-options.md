---
id: alignment-options
issue: "#1463"
input: "a workbook you export from Sheetwrite"
result: "`alignment-options-excel.xlsx`"
---

# Excel's alignment options (#1463)

Sheetwrite writes Format Cells › Alignment as SpreadsheetML's `<alignment>` ([ECMA-376](https://www.ecma-international.org/publications-and-standards/standards/ecma-376/) Part 1, §18.8.1) and paints each option as Microsoft describes it ([Align or rotate text in a cell](https://support.microsoft.com/en-us/office/align-or-rotate-text-in-a-cell-8b9d6b3a-1a2f-4ab5-9e61-81e3fd4bbe39)). Only Excel can confirm that it reads the attributes the same way and that the cells look alike.

1. In a Sheetwrite grid with column A 100 px wide, type these values and set these options in Format Cells › Alignment. Then export the workbook as XLSX.

   | Cell | Value | Alignment | Written as |
   |---|---|---|---|
   | A1 | `ab` | Horizontal Fill | `horizontal="fill"` |
   | A2 | `The quick brown fox jumps over the lazy dog` | Horizontal Justify | `horizontal="justify"` |
   | A3 | `Quarterly report` | Center Across Selection on A3:C3, B3 and C3 empty | `horizontal="centerContinuous"` |
   | A4 | `The quick brown fox jumps` | Horizontal Distributed (Indent), Indent 1 | `horizontal="distributed" indent="1"` |
   | A5 | `The quick brown fox` | Vertical Justify, row 5 three times as tall | `vertical="justify"` |
   | A6 | `A long label in a narrow cell` | Shrink to fit | `shrinkToFit="1"` |
   | A7 | `Turned` | Orientation 45 degrees | `textRotation="45"` |
   | A8 | `Turned` | Orientation -45 degrees | `textRotation="135"` |
   | A9 | `Stack` | Vertical Text | `textRotation="255"` |
   | A10 | `Indented` | Right (Indent), Indent 2 | `horizontal="right" indent="2"` |

2. Open the file in Excel. Expected: Excel opens it without a repair message, Format Cells › Alignment shows each cell's options as the table says, and each cell looks as it does in Sheetwrite: `ab` repeated across A1, A2's wrapped lines but the last spread to both edges, A3's text centered over A3:C3, A4's lines spread one indent level in from both edges, A5's lines from the top of the row to its bottom, A6 in a smaller font, A7 and A8 turned up and down, A9's letters one under another, A10 two levels in from the right. Record every cell that differs, with a screenshot.
3. In Excel, set A11 to `Excel` with Orientation 30 degrees and Center Across Selection on A11:B11, and save as `alignment-options-excel.xlsx`.
4. Import the saved file in Sheetwrite. Expected: A1 to A11 keep their options, A11 as `align: "centerAcrossSelection"` with no `textRotation`: Excel 16.0.20625 drops the orientation of a cell it centers across a selection, and its file writes A11 with the same `<alignment horizontal="centerContinuous" vertical="center"/>` as B3 and C3.
