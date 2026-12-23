---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
"@sheetwrite/xlsx": minor
---

**Breaking:** a cell can no longer hold a value of kind `"ref"`. Write a formula that names the other cell instead. A formula shows the same value, and it becomes `#REF!` when the row it names is deleted, as in Excel, where a `"ref"` cell went empty.

Saved documents and operations that hold a `"ref"` value, or a packed block with `refs`, are refused with an error that shows the formula to write. A workbook that an earlier version exported to XLSX with such cells still opens with their formulas, but its Sheetwrite metadata is skipped with an `invalid-metadata` warning.

- `{ kind: "ref", target }` in `CellValue`: use `{ kind: "formula", src: "=Data!A1" }`.
- `refs` in a packed cell block: add the cells to `formulas`.
- `Store.getRefTarget(addr)`: use `getFormula(addr)`.
- `refs` in `ClipboardWindowView` and in a compact range history: read `formulas`.
- `referenceSimulationLimit`: remove the option, because nothing needs the limit now.
- `admissionReferenceEntriesScanned` and `admissionReferenceMapsMaterialized` in the paged statistics: remove them, because nothing is scanned.
- The `"paged-reference-simulation"` issue: remove its case, because it can't occur.

In `@sheetwrite/wasm`:

- `referenceOffsets` and `referenceTargets` in a cell block: add the cells to `formulaOffsets` and `formulaSources`. The block writers of `CellStore` lose the two arguments.
- `CellStore.referenceTarget`, `referencesTargeting` and `captureReferences`: use `formulaSource` or `captureSources`.
- `referenceOffsets()` and `referenceTargets()` of `SourceSnapshot` and `RangeSnapshot`: use `formulaOffsets()` and `formulaSources()`.
- `RangeSnapshot.exportMemoryState(sheet)`: call it without the argument.
- `CellStore.persistedCellData(sheet)`: a record has seven fields before its formula text, without the source kind.
