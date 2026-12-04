---
"@sheetwrite/core": patch
---

A PivotChart's value axis now uses each value field's number format as the pivot's cells show it, as Excel's linked-to-source axis does. A value field shown as a Show Values As share, such as % of Column Total, now labels the axis 8.00% instead of 0.08. An exported XLSX PivotChart's number cache gets the same format.
