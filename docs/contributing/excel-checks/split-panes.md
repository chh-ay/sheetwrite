---
id: split-panes
issue: "#1476"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# View › Split (#1476)

Microsoft documents where View › Split puts its bars, that Split again removes them, and that the panes scroll on their own ([Split panes to lock rows or columns in separate worksheet areas](https://support.microsoft.com/en-us/office/split-panes-to-lock-rows-or-columns-in-separate-worksheet-areas-516a7001-b3ed-4122-a6bb-fd6d4a9d6434)), and that a split and frozen panes are separate window states ([Window.Split](https://learn.microsoft.com/en-us/office/vba/api/excel.window.split), [Window.FreezePanes](https://learn.microsoft.com/en-us/office/vba/api/excel.window.freezepanes)). These steps check the rest, which Sheetwrite follows. In a new workbook, fill A1:Z200 with any values (for example `=ROW()*100+COLUMN()` filled across).

1. Scroll so row 21 is the first row on screen and column C the first column. Select E25 and select **View › Split**.
2. Select **View › Split** again. Select C21, the top-left cell on screen, and select **View › Split**.
3. Select **View › Split** to remove the split. Select E21, in the first row on screen, and select **View › Split**.
4. Double-click the vertical split bar.
5. Split at E25 again. Point at the top pane and turn the mouse wheel. Then point at the bottom pane and turn it.
6. Click a cell in the top-left pane, then press Down Arrow until the active cell passes the top pane's last row.
7. Drag the horizontal bar into the column headers. Split at E25 again and drag the vertical bar past the window's right edge.
8. Split at E25, select **View › Freeze Panes › Freeze Panes**, then select **View › Split**.
9. Open the workbook with a split in Excel for iPhone or iPad, or Android.
10. Split at E25, scroll the top-left pane down a few rows, and set the zoom to 200 % with the status bar's slider.

Expected, as Sheetwrite does:

- Step 1: one horizontal bar above row 25 and one vertical bar left of column E, as on screen; the bottom-right pane starts at E25, and the top-left pane still shows C21.
- Step 2: the split goes. Then the window splits into four equal panes.
- Step 3: only a vertical bar, left of column E.
- Step 4: the vertical bar goes.
- Step 5: the wheel scrolls the pane under the pointer.
- Step 6: the top pane scrolls to keep the active cell in it; the bottom pane does not move.
- Step 7: each bar goes when it leaves the cells.
- Step 8: Freeze Panes freezes at the split; Split then removes the freeze and splits at the active cell.
- Step 9: the split shows, but the app has no command to move or remove it.
- Step 10: the bars stay where they are in the window, and each pane still starts at the cell it started at, now twice as large.

If Excel scrolls the active pane with the wheel instead of the pane under the pointer, freezes at the active cell in step 8, shows no panes in step 9, or moves the bars or the panes' first cells in step 10, write that down. Sheetwrite then follows Excel.
