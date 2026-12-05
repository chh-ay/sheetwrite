---
"@sheetwrite/xlsx": patch
---

Conditional-format formulas convert between the file's spelling and the editor's, as cell formulas do: import reads `_xlfn.XOR(…)` as `=XOR(…)`, and export writes the `_xlfn.` prefix back, so Excel reads the function. Relative references stay written for the top-left cell of the rule's first area.
