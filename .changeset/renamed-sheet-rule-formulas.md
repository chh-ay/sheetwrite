---
"@sheetwrite/core": patch
---

Renaming a sheet writes the new name into the formulas of conditional formats and data validation rules that name it, as Excel does: after `Data` becomes `Sales Data`, `=Data!$A$1>5` reads `='Sales Data'!$A$1>5`. Before, these formulas kept the old name, which no sheet has any more, in the rule dialogs, in a saved document and in an XLSX export. Undoing the rename restores the formulas as they were written.
