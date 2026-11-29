---
"@sheetwrite/core": patch
---

The name box and `goToCell` accept any column up to XFD, as Excel does. A column past the sheet's own was refused when the grid was too narrow to draw it, as on a phone. The grid now widens to reach that column.
