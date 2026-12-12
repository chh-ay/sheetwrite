---
"@sheetwrite/core": patch
---

A PivotTable's compact row labels are left-aligned whatever their type, as Excel's are: a year, a date or another number in a compact row field now starts at the left of its cell, at its level's indent, like the text labels around it, and so does the Grand Total label. Outline and tabular row labels and column labels keep their type's alignment, so numbers there still sit right.
