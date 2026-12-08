---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

Relationships of the data model can be inactive, as in Excel: `active: false` on a relationship, or the Active box in the Relationships panel. Two tables may then relate through several key pairs, with one active path between them. A measure turns an inactive relationship on with `USERELATIONSHIP` as a `CALCULATE` filter argument, so `=CALCULATE(SUM(Orders[Qty]), USERELATIONSHIP(Orders[ShipDay], Days[Day]))` is the quantity shipped on each day. Pivots group only through active relationships, and the values were checked against Excel's own data model.

XLSX export writes an inactive relationship into Excel's data model as Excel does, so Excel lists it as inactive and computes `USERELATIONSHIP` measures with the same values, and import reads the inactive relationships of an Excel data model.
