---
---

Undo in the engine's `Workbook` brings a deleted row back between the rows that were around it, and a deleted column beside its own rows after somebody has sorted them. It also works after the sheet has grown to Excel's last row or column, and leaves a cell alone that somebody else's value has closed since. Deleting a row or column beside many formulas is faster. The grid doesn't use this `Workbook` yet, so nothing changes for apps.
