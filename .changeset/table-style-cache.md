---
"@sheetwrite/core": patch
---

Draw table styles with less work per window: the grid keeps each table style laid over a cell style for later windows instead of building it again, and reads a whole row of a table's styles by band.
