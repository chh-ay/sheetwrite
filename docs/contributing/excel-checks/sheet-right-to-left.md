---
id: sheet-right-to-left
issue: "#1476"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# General alignment and keys on a right-to-left sheet (#1476)

Sheetwrite's Page Layout › Sheet Right-to-Left shows a sheet as Excel does. Microsoft's [Advanced options](https://support.microsoft.com/en-us/excel/advanced-options) page puts A1 at the top right, the row numbers on the right, the vertical scroll bar on the left and cell-specific controls on the left of cells. Excel 2003's help, [About right-to-left language features](https://documentation.help/MS-Office-Excel-2003/xlhowAboutRighttoleftLanguageFeatures.htm), says General left-aligns left-to-right text and right-aligns right-to-left text whatever the sheet's direction, and [About differences between right-to-left and left-to-right worksheets](https://documentation.help/MS-Office-Excel-2003/xlconbidiAboutDifferencesRTLAndLTRSheets.htm) puts the fill handle at a cell's lower left and the comment indicator at its upper left. Neither page says where a General number sits, nor where Align Left puts text, nor which way the arrow keys move. In a new workbook:

1. Type `42` in A1, `Total` in A2, `שלום` in A3 and `12 مرحبا` in A4. Widen column A to about three times its width.
2. Choose **Page Layout › Sheet Right-to-Left**. Note on which side of its cell each of A1:A4 shows.
3. Select A2 and choose **Home › Align Left**. Note on which side of the cell `Total` shows.
4. Select B1 and press **Right Arrow** once. Note the active cell. Press **Left Arrow** once and note it again.
5. Type `1` in C1 and `2` in C2, select C1:C2 and drag the fill handle down to C5. Note the side of the cell the handle is on.

Expected (what Sheetwrite does):

- Step 2: `42` at the right of A1, `Total` at the left of A2, `שלום` at the right of A3 and `12 مرحبا` at the right of A4.
- Step 3: `Total` at the left of A2.
- Step 4: Right Arrow makes A1 active; Left Arrow then makes B1 active again.
- Step 5: the handle is at the lower left of C2, and C3:C5 hold 3, 4 and 5.
