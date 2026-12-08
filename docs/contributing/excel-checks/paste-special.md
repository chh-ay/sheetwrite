---
id: paste-special
alias: 17
issue: "#821"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# Paste Special's operations on formulas and text (#821)

Sheetwrite's Paste Special follows Excel's Paste options page, which does not say what an operation does with formulas and text. Check these in a new workbook:

1. Type `10` in A1, `=A1*2` in A2, `abc` in A3 and leave A4 blank. Type `1` in C1, `=5` in C2, `7` in C3 and `xyz` in C4.
2. Select A1:A4, **Copy**. Select C1, **Home › Paste › Paste Special…**, choose **Values** and **Add**, **OK**.
3. Undo, then do step 2 again with **All** and **Add**, then with **Divide** and `0` typed in A1.

Expected (what Sheetwrite does): with Values and Add, C1 is `11`, C2 is the formula `=(5)+20`, C3 stays `7` (the copied text leaves it), C4 stays `xyz` (the target's text stays). With All and Add, C2 is `=(5)+(C1*2)`: the copied `=A1*2` shifted two columns, as a copy shifts it. Dividing a number by a copied `0` gives the value `#DIV/0!`, not a formula. Record the cell contents Excel shows, formulas included.
