---
"@sheetwrite/core": patch
---

The formula bar refuses more of the formulas Excel refuses when they are entered: a value where ISFORMULA, FORMULATEXT, RANK, RANK.EQ, RANK.AVG or a database function (DSUM and the other D functions) takes a reference, a LAMBDA parameter that is not a name, and a value in a union such as `=SUM((A1,1))`. It now accepts INDEX's fourth argument, `area_num`, which picks one area of a union reference.
