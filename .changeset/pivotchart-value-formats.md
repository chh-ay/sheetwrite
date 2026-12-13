---
"@sheetwrite/core": patch
"@sheetwrite/xlsx": patch
---

A Show Values As share now shows as a percentage everywhere the pivot's values appear. A value field shown as % of Column Total, for example, reads 8.00% instead of 0.08:

- on a PivotChart's value axis, as Excel's linked-to-source axis shows it;
- in a dashboard's pivot view;
- in the cells an XLSX export writes for a dashboard pivot or a pivot kept in metadata.

A native XLSX pivot now writes % of Row Total, % of Column Total, % of Grand Total and Index as the data field's `showDataAs`, and a share without its own format as the built-in `0.00%` format, as Excel writes them; import reads them back. A pivot that uses another Show Values As calculation stays in Sheetwrite metadata, with a warning, instead of a native pivot that would show plain sums.
