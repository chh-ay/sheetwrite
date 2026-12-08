---
id: highlight-rule-defaults
issue: "#1619"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# The values Highlight Cells Rules dialogs open with

Excel fills a Highlight Cells Rules dialog's box from the selection as it opens, so the rule shows on the cells at once. Microsoft's pages call it a "pre-filled" value but don't say how Excel picks it. A Microsoft Q&A test found the midpoint of the selection's lowest and highest numbers for Greater Than ([Conditional Formatting in Excel: Greater Than or Less Than](https://learn.microsoft.com/en-us/answers/questions/5166277/conditional-formatting-in-excel-greater-than-or-le)). Sheetwrite fills the boxes as written below. Type `11, 20, 35, 50, 99` in A1:A5 and `North` in B1.

1. Select A1:A5 with A1 active. Open **Home › Conditional Formatting › Highlight Cells Rules › Greater Than**, record the box's value, then Cancel. Sheetwrite: `55`, the midpoint of 11 and 99.
2. The same with **Less Than**. Sheetwrite: `55`.
3. The same with **Between**. Sheetwrite: `33` and `77`, a quarter and three quarters of the way from 11 to 99.
4. The same with **Equal To**. Sheetwrite: `11`, the active cell's value.
5. Select A3:A5 with A5 active, then open **Equal To** again. Sheetwrite: `99`.
6. Select B1 and open **Greater Than** and **Equal To**. Sheetwrite: an empty box for Greater Than (B1 holds no number) and `North` for Equal To.

Record each value Excel shows.
