---
id: range-operators
issue: "none"
input: "none; type the values into a new workbook"
result: "`range-operators-excel.xlsx`"
---

# The range operator between any references, and trim references

Microsoft documents `:` as the range operator, "one reference to all the cells between two references" ([calculation operators and precedence](https://support.microsoft.com/en-us/office/calculation-operators-and-precedence-in-excel-48be406d-4975-4d31-b2b8-7af9e0e2878a)), and the trim references `:.`, `.:` and `.:.` as the operator forms of TRIMRANGE ([TRIMRANGE](https://support.microsoft.com/en-us/office/trimrange-function-d7812248-3bc5-4c6b-901c-1afa9564f999)). The pages do not say what a chain such as `A1:A2:A3` covers, which operands `:` takes, how Excel writes either form back or stores it in a file, or what it refuses. Excel 16.0.20625 gave the results below, and Sheetwrite gives the same.

1. In a new workbook, type 1 to 5 in A1:A5, 10, 20 and 30 in B1:B3, 1, 2 and 3 in C3:C5, 1 in K3 and 2 in L4. Define the name `pC` for `=Sheet1!$A$3` and `pV` for `=5`.
2. Type each formula below in column Z, from Z30 down, one per cell, so that no row or column a formula reads holds formulas. Type the formulas in the second table the same way.
3. Save as `range-operators-excel.xlsx`, and read the formulas in `xl/worksheets/sheet1.xml`.

Expected for the range operator: each formula shows the value in the second column, and the formula bar shows it as typed, in upper case, except that the first two ends, which make one written range, are put top-left first (`A3:A1:A2` shows as `A1:A3:A2`, `A5:A4:A3:A2` as `A4:A5:A2:A3`). The file stores each one as it is typed, and a formula whose result covers cells, such as `=A1:A2:A3`, as a dynamic array.

| Formula | Shows |
|---|---|
| `=SUM(A1:A2:A3)` | 6 |
| `=SUM(A1:B2:A3)` | 66 |
| `=ROWS(A:A:C:C)` | 1048576 |
| `=COLUMNS(A1:A3:5:5)` | 16384 |
| `=SUM(A1:INDEX(A1:A5,3))` | 6 |
| `=SUM(INDEX(A1:A5,2):A4)` | 9 |
| `=SUM(A1:OFFSET(A1,2,0))` | 6 |
| `=SUM(A1:IF(TRUE,A3,A4))` | 6 |
| `=SUM(A1:CHOOSE(2,A2,A4))` | 10 |
| `=LET(x,A3,SUM(A1:x))` | 6 |
| `=SUM(A1:pC)` | 6 |
| `=SUM(pC:A5)` | 12 |
| `=SUM((A1,B1):A4)` | 70 |
| `=SUM((A1:A3 A2:B2):B3)` | 55 |
| `=SUM(A1:@A3)` | 6 |
| `=COUNTIF(A1:A2:A3,">1")` | 2 |
| `=VLOOKUP(3,A1:A2:B5,2,FALSE)` | 30 |
| `=SUM(A1:INDEX(A1:A5,9))` | `#REF!` |
| `=SUM(A1:pV)` | `#VALUE!` |
| `=SUM(A1:nope)` | `#NAME?` |
| `=SUM(A1:Sheet2!A3)` | `#VALUE!` |

Expected for the trim references: each formula shows the value in the second column; the formula bar drops spaces around the operator (`C1 :. C8` shows as `C1:.C8`); and the file stores `C1:.C8` as `_xlfn._TRO_TRAILING(C1:C8)`, `C1.:C8` as `_xlfn._TRO_LEADING(C1:C8)` and `C1.:.C8` as `_xlfn._TRO_ALL(C1:C8)`, with any sheet inside the call. A defined name `=Sheet1!$C$1:.$C$8` is stored as `_xlfn._TRO_TRAILING(Sheet1!$C$1:$C$8)` in `xl/workbook.xml`.

| Formula | Shows |
|---|---|
| `=ROWS(C1:.C8)` | 5 |
| `=ROWS(C1.:C8)` | 6 |
| `=ROWS(C1.:.C8)` | 3 |
| `=ROWS(C.:C)` | 1048574 |
| `=COLUMNS(J1:.M8)` | 3 |
| `=COLUMNS(3.:.4)` | 12 |
| `=ROWS(E1:.E8)` | `#REF!` |
| `=ROWS(C1:.C4:C8)` | 8 |
| `=COUNTIF(C1:.C8,">1")` | 2 |
| `=INDEX(C1.:.C8,2)` | 2 |
| `=ROWS(C1.:.C8 C4:D4)` | 1 |

A cell that holds a formula is not blank to a trim reference, even when the formula returns `""`: with `=""` in C9, `=ROWS(C1:.C9)` shows 9, while `=ROWS(TRIMRANGE(C1:C9))` shows 7.

4. Type each of these formulas. Expected: Excel refuses every one: `=SUM(A1:5)`, `=SUM(A1:(1+2))`, `=SUM(A1:"A3")`, `=SUM(A1:{1})`, `=SUM(A1:#N/A)`, `=SUM(A1:-A3)`, `=SUM(A1:SUM(A2))`, `=ROWS(C1:.INDEX(C:C,8))`, `=LET(x,C8,ROWS(C1:.x))`, `=ROWS(C1:C4:.C8)`, `=ROWS(C1: .C8)`, `=ROWS((C1):.C8)`, `=ROWS(Sheet1!C1.:.Sheet1!C8)`, `=ROWS(Sheet1:Sheet2!C1:.C8)` and `=_xlfn._TRO_ALL(C1:C8)`.

Not covered: Excel also takes `C1..C8` as `C1:C8` and `A1:Y1#` as the spill of `A1:Y1`; Sheetwrite does not read either. Excel takes the reference that XLOOKUP or a LAMBDA call returns on either side of `:` (`=SUM(A1:XLOOKUP(3,A1:A5,A1:A5))` and `=SUM(A1:LAMBDA(r,r)(A3))` show 6), where Sheetwrite gives `#VALUE!`. Sheetwrite takes the typed `=_xlfn._TRO_ALL(C1:C8)` as an unknown function (`#NAME?`) and `=ROWS(C1. :C8)` as a name `C1.` before `:`, which Excel refuses.
