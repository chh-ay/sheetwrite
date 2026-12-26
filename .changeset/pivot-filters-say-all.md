---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

A pivot's filter at "(All)" counts every row, also those with a new item. Before, it was a list of the items of that moment: a new product was left out of the totals, and the filter showed "(Multiple Items)", though nobody had changed it (#2417).

- **With some items unticked, a new item stays out, as in Excel.** If an XLSX file has "Include new items in manual filter" switched on, new items count. Before, that setting was ignored, and lost when the file was saved. It works the same for report filters, row and column fields, and slicers.
- **A single chosen item stays chosen** when the source has no other item. The filter showed "(All)" then, and `GETPIVOTDATA` gave `#REF!` for the item; now it gives its value.
- **A field with more than 10,000 items can stand in the Filters area.** If somebody unticks an item of such a field, the grid says that this isn't possible. Before, all items after the first 10,000 dropped out of the totals.
- **Files saved with an earlier version** can hold a list that once was "(All)", if a new item came before the file was saved. Nobody can tell these apart from a real choice, so such a filter keeps its items. Tick "(Select All)" in it once. A filter or slicer that kept no item at all shows all items now, with a warning, because Excel has no such filter.

**Breaking:** a filter lists its items in `only` or `allBut`, no longer in `values`. `setSlicerSelection` takes the same, and refuses a plain list.

```ts
// Before
filters: [{ field: 2, values: ["Desk", "Chair"] }];
grid.setSlicerSelection("region-slicer", ["East"]);

// After
filters: [{ field: 2, only: ["Desk", "Chair"] }]; // these two, and no new item
filters: [{ field: 2, allBut: ["Lamp"] }]; // all but this one, new items too
filters: [{ field: 2 }]; // "(All)"
grid.setSlicerSelection("region-slicer", { only: ["East"] });
```
