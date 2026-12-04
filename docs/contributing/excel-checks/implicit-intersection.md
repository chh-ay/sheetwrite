---
id: implicit-intersection
alias: 28
issue: "none"
input: "a workbook you export from Sheetwrite"
result: "`implicit-intersection-excel.xlsx`"
---

# Implicit intersection (`@`)

Microsoft documents where Excel shows `@` in a formula without dynamic-array metadata for ranges, INDEX, OFFSET and user-defined functions ([implicit intersection operator](https://support.microsoft.com/en-us/office/implicit-intersection-operator-ce3be07b-0101-4450-a24e-c1c999be2b34)), and lists the functions that can return ranges or arrays ([Excel functions that return ranges or arrays](https://support.microsoft.com/en-us/office/excel-functions-that-return-ranges-or-arrays-7d1970e2-cbaa-4279-b59c-b9dd3900fc69)). It does not say what Excel shows for an array constant or for ROW of a range in such a formula, or what it writes for `@` before a defined name of several cells. Sheetwrite reads a legacy formula as described in [implicit intersection in XLSX files](/docs/features/formulas/operators/#implicit-intersection-in-xlsx-files).

1. In a Sheetwrite grid, type `1` to `5` in A1:A5 and define the name `Prices` for A1:A5.
2. Type these formulas in column B and export the workbook as XLSX. Sheetwrite writes each one as the third column says.

   | Cell | Formula | Written as | Sheetwrite shows |
   |---|---|---|---|
   | B2 | `=@A1:A5` | `<f>A1:A5</f>` | `2` |
   | B3 | `=@Prices` | `<f>_xlfn.SINGLE(Prices)</f>` | `3` |
   | B4 | `=@{10,20,30}` | `<f>{10,20,30}</f>` | `10` |
   | B5 | `=@ROW(C1:C3)` | `<f>ROW(C1:C3)</f>` | `1` |
   | B6 | `=SUM(A1:A3*A3:A5)` | a dynamic array, `cm="1"` | `26` |

3. Open the file in Excel. Expected: B2 to B5 show the formulas with `@` as Sheetwrite does, and B6 shows `=SUM(A1:A3*A3:A5)` without `@` or braces, with the same values. Record each formula and value that differs.
4. In Excel, type `=@Prices` in B8 and save as `implicit-intersection-excel.xlsx`. Record the `<f>` of B8 in `xl/worksheets/sheet1.xml`.
5. Import the saved file in Sheetwrite. Expected: B2 to B6 come back as Excel showed them. If Excel wrote B8 as `<f>Prices</f>`, Sheetwrite reads it as `=Prices`, which spills: the formula text does not tell that `Prices` refers to several cells. Record what Sheetwrite shows for B8.
