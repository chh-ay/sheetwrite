---
id: sort-dialog
issue: "#1502"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# The Sort dialog's levels (#1502)

Sheetwrite's Data › Custom Sort follows Excel's Sort dialog (Data › Sort). Microsoft's [Sort data in a range or table](https://support.microsoft.com/en-us/office/sort-data-in-a-range-or-table-62d0b95d-2a90-4610-a6ae-2e545c4a4654) page names its buttons but not these details. In a new workbook:

1. Type `Item` in A1 and `Qty` in B1, then `fig`, `apple`, `fig` in A2:A4 and `2`, `3`, `1` in B2:B4. Select A2 and choose **Data › Sort**.
2. Note the Column box of the **Sort by** level, and whether **My data has headers** is checked.
3. Choose `Item` under **Sort by**. Choose **Add Level**, and note the new level's Column box. Choose `Qty` in it, and note its Order choices.
4. With the **Then by** level selected, choose **Copy Level** and then **OK**. Note the message.
5. Select the first level and choose **Add Level**: note where the new level appears. Choose **Delete Level** until no level is left, then **OK**.
6. Choose **Add Level**, `Item` and, under **Order**, **Custom List…**. Select the `Sun, Mon, …` list, note its entries and the Add and Delete buttons, and choose **OK**. Open the Order list again and note its choices. Choose **Custom List…** once more, type `fig`, Enter, `apple` under **NEW LIST**, and choose **OK**, then **OK** in the Sort dialog.

Expected (what Sheetwrite does):

- Step 2: the Column box is empty and **My data has headers** is checked.
- Step 3: the new level's Column box is empty; for `Qty` the Order choices are Smallest to Largest and Largest to Smallest.
- Step 4: the dialog stays open with "'Qty' is being sorted by values more than once. Delete the duplicate sort condition and try again."
- Step 5: the new level appears right under the selected one. With no level left, OK closes the dialog and sorts nothing.
- Step 6: the built-in list's entries are greyed out and Add and Delete are unavailable. The Order list holds A to Z, Z to A, `Sun, Mon, Tue, Wed, Thu, Fri, Sat`, `Sat, Fri, Thu, Wed, Tue, Mon, Sun` and Custom List…. After the new list, A2:A4 reads `fig`, `fig`, `apple`, and **Custom lists** shows `fig, apple` with Delete available; delete it afterwards ("List will be permanently deleted.").
