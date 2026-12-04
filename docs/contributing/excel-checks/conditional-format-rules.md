---
id: conditional-format-rules
issue: "#1485"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# Conditional formats that Microsoft's pages leave open

Microsoft's pages list the rule types ([ConditionalFormatValues](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.conditionalformatvalues), [ConditionalFormattingOperatorValues](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.conditionalformattingoperatorvalues)) and the Home › Conditional Formatting rules ([Use conditional formatting to highlight information](https://support.microsoft.com/en-us/office/use-conditional-formatting-to-highlight-information-fed60dfa-1d3f-4e13-9ecb-f1951ff89d7f)), but not these details. Type `3, 1, 4, 1, 5, 9, abc` in A1:A7 and leave A8 blank. Add each rule to A1:A8 alone, through **Home › Conditional Formatting**, and record which cells it formats.

1. **Highlight Cells Rules › Between** 6 and 2. Sheetwrite: A1, A3, A5 (bounds in either order).
2. **Highlight Cells Rules › Greater Than** 4. Sheetwrite's `compare` rule (what an imported `cellIs` with a reference becomes): A5, A6, A7 (`abc` is greater than any number). Sheetwrite's own `greaterThan` rule: A5, A6.
3. **Highlight Cells Rules › Less Than** 2. Sheetwrite's `compare` rule: A2, A4, A8 (the blank A8 is 0).
4. **Top/Bottom Rules › Top 10%**. Sheetwrite: A6 (10 % of 6 numbers rounds down to 0, and at least one counts).
5. **Top/Bottom Rules › Bottom 10 Items** with 2. Sheetwrite: A2, A4 (both tie for the lowest two).
6. **Top/Bottom Rules › Above Average**, then **More Rules › 1 std dev above**. Sheetwrite: A3, A5, A6 for the first (mean 3.83), A6 for the second (sample standard deviation 2.99, so above 6.82).
7. **Highlight Cells Rules › Duplicate Values**, with `ABC` typed in A8. Sheetwrite: A2, A4, A7, A8 (text without case; a blank cell never counts).
8. **Data Bars › Gradient Fill**, then type `-4` in A2. Sheetwrite: A2's bar is red and grows left from an axis at 4/13 of the cell's width; A6's bar fills the rest.
9. Put `-4` back to `1` in A2. Select A5:A6, then Ctrl-select A1:A2, so A5 is the active cell. **New Rule › Use a formula** with `=A5>2`, then **Top/Bottom Rules › Top 10 Items** with 3 on the same selection. Open **Manage Rules** and record what Applies to shows and in which order. Sheetwrite: Applies to `=$A$5:$A$6,$A$1:$A$2`; the formula formats A1, A5 and A6 (each cell reads itself, A1:A2 above the first area too); Top 3 formats A1, A5 and A6 (3, 5 and 9 of A1:A2 and A5:A6 together, not A3's 4 between them). Save the workbook and record the `sqref` of the two rules and the cell their formula is written for.
10. Clear the rules. Select A1:A2 with A1 active. **New Rule › Use a formula** with `=XOR(A1>1,B1>1)`, then **Highlight Cells Rules › Greater Than** with `=IFNA($B$1,0)`. Save the workbook and record the two `<formula>` texts in `sheet1.xml`. Then select A2 and open **Manage Rules**, and record the formula that the first rule shows. Sheetwrite: the file holds `_xlfn.XOR(A1>1,B1>1)` and `_xlfn.IFNA($B$1,0)`; Sheetwrite reads them back as `=XOR(A1>1,B1>1)` and `=IFNA($B$1,0)`, written for A1, the top-left cell of the rule.
11. Clear the rules. On A1:A8, apply **Data Bars › Gradient Fill › Blue Data Bar**, **Data Bars › Solid Fill › Blue Data Bar**, **Color Scales › Green - Yellow - Red Color Scale**, **Color Scales › White - Red Color Scale** and **Icon Sets › 3 Arrows (Colored)**. Save the workbook and record each rule's `cfvo` types and values and its colours (`color`, `x14:borderColor`, the `colorScale` colours in order). Then select A2 and use **Clear Rules › Clear Rules from Selected Cells**, and record what Applies to shows in **Manage Rules**. Last, record the KeyTips that **Alt, H, L** shows, and those of each submenu. Sheetwrite: data bars from the lowest to the highest number in `#638EC6`, the gradient one with a `#638EC6` border and the solid one without; Green - Yellow - Red is `#F8696B` at the lowest number, `#FFEB84` at the 50th percentile and `#63BE7B` at the highest; White - Red is `#F8696B` at the lowest and `#FCFCFF` at the highest; 3 Arrows at 0, 33 and 67 percent; Applies to `=$A$1,$A$3:$A$8` for each rule; KeyTips L, then H, T, D, S, I and C, then G, L, B, E, T, A, D under Highlight Cells Rules, T, P, B, O, A, V under Top/Bottom Rules, and S, E under Clear Rules.

Record the formatted cells after each step.
