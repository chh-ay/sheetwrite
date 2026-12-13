---
id: union-name
issue: "#1482"
input: "none; type the values into a new workbook"
result: "`union-name-excel.xlsx`"
---

# A defined name that refers to a union of areas (#1482)

Name Manager accepts several areas in **Refers to**, joined by commas without parentheses, and saves the name that way ([Define and use names in formulas](https://support.microsoft.com/en-us/office/define-and-use-names-in-formulas-4d0f13ac-53b7-422e-afd2-abd7ff379c64)).

1. In a new workbook, type 1, 2, 3 in Sheet1!A1:A3 and 10, 20, 30 in B1:B3.
2. Select **Formulas › Name Manager › New**. Name it `Picked`, set **Refers to** to `=Sheet1!$A$1,Sheet1!$B$2:$B$3`, and select **OK**.
3. Type these formulas in D1:D7:
   - `=SUM(Picked)`
   - `=COUNT(Picked)`
   - `=LARGE(Picked,2)`
   - `=AREAS(Picked)`
   - `=INDEX(Picked,2,1,2)`
   - `=SUM((Picked,Sheet1!$A$2))`
   - `=Picked`
4. Save as `union-name-excel.xlsx`.

Expected: D1:D7 show 51, 3, 20, 2, 30, 53 and `#VALUE!`, which Sheetwrite returns for the same formulas. Name Manager lists **Refers to** as `=Sheet1!$A$1,Sheet1!$B$2:$B$3`, and `xl/workbook.xml` holds `<definedName name="Picked">Sheet1!$A$1,Sheet1!$B$2:$B$3</definedName>`, the text Sheetwrite reads and writes back.
