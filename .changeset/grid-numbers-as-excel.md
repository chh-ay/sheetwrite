---
"@sheetwrite/core": minor
"@sheetwrite/charts": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": patch
---

The grid shows numbers and dates with the same rules as `TEXT`, Find and CSV files, and more number formats look as they do in Excel:

- A format without a digit before the point shows the whole part: 2.5 in `.0` is `2.5`. It was `.5`.
- Excel's Long Date shows `January 1`, not `January 01`. `[$-F800]` and `[$-F400]` show the long date and the long time of the column's `numberLocale`.
- With three sections and a condition in the first, the second takes the negative numbers and the third the rest.
- A General number in a narrow column shortens as in Excel, which counts characters instead of measuring them. A small number shows in full when it fits: `0.00001`.
- A percentage such as `1999%` reads as 19.99 exactly, in cells of a CSV file, in `VALUE` and in conditions.
- A new number format or `numberLocale` of a column shows at once, not only after the next change of the layout.

**Breaking:** `formatNumber`, and `renderChartSvg` of `@sheetwrite/charts/svg`, need a loaded engine. Call `await initSheetwrite()` once before you use them; until then they throw an error that says so. The React, Vue and Svelte components load the engine when they mount.

```ts
import { renderChartSvg } from "@sheetwrite/charts/svg";
import { formatNumber, initSheetwrite } from "@sheetwrite/core";

await initSheetwrite(); // new: once, before the first call
formatNumber(1234.5, "#,##0.00");
renderChartSvg(view, { width: 320, height: 200 });
```

**Breaking:** `¤` in a number format shows as `¤`, as in Excel. It showed `$`. Write the currency sign you want, such as `[$€-407]`.
