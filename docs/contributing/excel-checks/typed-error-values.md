---
id: typed-error-values
issue: "#1460"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# Typing Excel's newer error values (#1460)

Microsoft documents the seven error constants `#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!` and `#N/A` that a cell can hold as values ([ERROR.TYPE function](https://support.microsoft.com/en-us/office/error-type-function-10958677-7c8d-44f7-ae77-b9a9ee6eefaa)). It does not say whether typing one of the newer errors stores an error value. Excel 16.0.20625 stores `#SPILL!`, `#CALC!` and `#GETTING_DATA` as error values too (ERROR.TYPE 9, 14 and 8), and so does Sheetwrite, in any letter case; every other entry that starts with `#` stays text. Check in a new workbook:

1. Type `#n/a` in A1 and `=ISNA(A1)` in B1. Sheetwrite: A1 shows `#N/A` and B1 `TRUE`.
2. Type `#SPILL!` in A2 and `=ISERROR(A2)` in B2. Sheetwrite: `TRUE`.
3. Type `#CALC!` in A3 and `=ISERROR(A3)` in B3. Sheetwrite: `TRUE`.
4. Type `#GETTING_DATA` in A4 and `=ISERROR(A4)` in B4. Sheetwrite: `TRUE`.
