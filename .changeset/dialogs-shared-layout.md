---
"@sheetwrite/core": patch
---

Move every dialog onto the shared dialog layout. Format Cells, Data Validation, Paste Special, the Insert and Delete choices, the merge warning, the data-validation error alert and Move or Copy now use the same fields, tabs, choice rows and button rows at the 32 px (44 px on touch) target in both themes. Format Cells lists its date and time types as the cell's value in each format and its negative-number choices in the chosen format, and says why OK is refused for an empty custom code. The merge warning lists the values it would discard, one per line, with a Merge button. When a rule has no message of its own, the error alert shows Excel's default text, then what the rule allows, with its bounds in the cell's number format.
