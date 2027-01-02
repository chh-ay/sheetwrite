# @sheetwrite/xlsx

## 0.9.0

### Minor Changes

- [#2467](https://github.com/chh-ay/sheetwrite/pull/2467) [`c4ce200`](https://github.com/chh-ay/sheetwrite/commit/c4ce2005fb2ffd00490764c450c94503814feb3f) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine reads the rows of the tables that only Excel's data model holds, straight from the model's part of the file. A damaged table costs only itself, and `store.getStoredTableStatus(id)` says why; before, one damaged table left all of them without rows. A damaged file that claims billions of rows is refused before memory is reserved for them.
  
  **Values of large tables are no longer lost.** In a table that only the data model holds, some values could be read as blank, from about 50,000 rows on. Totals were wrong, and Excel couldn't read the data model of a file that was then saved. Now every value is read, and a part that can't be read is an error, never a blank.
  
  **Columns of Excel's type Currency have their real values.** In a table that only the data model holds, they were read 10,000 times too large: 1.2345 became 12,345, every total over them was wrong, and a saved file could get the wrong numbers. A saved file also keeps the type Currency. Tables whose column got another type in Excel after it was loaded, which were left out with a message, are read now.
  
  Such a workbook, once it's saved and opened again, no longer needs the XLSX add-on for these rows, and `@sheetwrite/xlsx` starts no worker for them.
  
  **Breaking:** nothing has to be written instead, because the engine does the work itself. These are gone:
  
  - from `@sheetwrite/core`: the add-on part `modelStore` and the types `XlsxModelStoreReader`, `DecodedStoredTable`, `DecodedStoredColumn` and `StoredColumnValues`
  - from `@sheetwrite/wasm`: `setStoredTable`, `setStoredTextColumn`, `setStoredNumberColumn`, `setStoredArithmeticColumn` and `setRelationships`; `checkRelationship` replaces `relationshipStatus` and `relationshipKeyStatus`

- [#2405](https://github.com/chh-ay/sheetwrite/pull/2405) [`f21ddc1`](https://github.com/chh-ay/sheetwrite/commit/f21ddc19f2a0c4a3d12584f777fb9fb6ea19a334) Thanks [@chh-ay](https://github.com/chh-ay)! - Saving a workbook keeps Excel's data model as Excel wrote it until somebody changes the data model itself. Before, a note, a wider column or a changed number on a sheet with one of its tables removed the data model from the saved file, and a table that was added to the data model without a query lost it with every save.
  
  The data model also stays when a table that it loaded is renamed or deleted, or its sheet is, as in Excel: the model keeps the rows, and pivots and measures go on reading them. Workbooks in which Excel did this open with the table, its relationships and its measures. Pivots over the data model stay pivots, too, and refresh from Excel's own model, with the names that their summaries have there. Moving, renaming, restyling or removing such a pivot, or inserting a row above it, leaves the data model alone; only a pivot that needs a new column or summary changes it. Without a data model, the saved file has no connection to one any more; Excel refused such files. Whenever the saved file doesn't have Excel's data model as Excel wrote it, for example after a new measure, the warning says so in a plain sentence with `lost`, and `Grid.confirmXlsxExport` asks before the file is written. Such a warning also arrives when there are more than 64 others. The same holds for a table that Excel can't refresh from its query any more, and for a pivot over the data model that can only be saved as cells.
  
  A data model over 64 MB stays in the grid and in the saved file, if you raised `maxPreservedBytes` to open it. Before, the grid dropped it, and the save named a wrong reason.
  
  A measure with two minus signs in a row, such as `=SUM(Orders[Amount])--1`, isn't written to Excel's data model any more: Excel reads everything after them as a comment, and the result was wrong. A warning names the measure.
  
  **Breaking:** `XlsxSourceDataModel` no longer has `sheets`, because changed cells don't matter any more, and it has `pivots`, the PivotTables over the data model that the opened file held, and `needs`, the columns and summaries that they needed. `XlsxSourceDefinedName` and `XlsxSourceModelTable` have the optional `worksheetTable`, the worksheet table that a hidden name or a table of the model stands for, and `XlsxSourceModelTable` also its name at import, `worksheetTableName`.

- [#2290](https://github.com/chh-ay/sheetwrite/pull/2290) [`764e594`](https://github.com/chh-ay/sheetwrite/commit/764e5943c4575830ffc96d07efc402f53344f2b5) Thanks [@chh-ay](https://github.com/chh-ay)! - **Workbooks with many large, mostly empty sheets open now, and take far less memory.** Until now empty cells counted toward the size limit, so 50 sheets with only a few filled cells each could be refused.
  
  **Breaking:** one limit replaces three. `maxFilledCells` (25,000,000 by default and at most) counts the cells of the whole workbook that have content or a format of their own. `maxDenseCells`, `maxLocalPagedCells` and `maxLogicalCellsPerSheet` are gone from `SnapshotResourceLimits`.
  
  - If you lowered `maxDenseCells` or `maxLocalPagedCells` to bound memory for untrusted files, set `maxFilledCells` instead.
  - An edit that would fill too many cells is rejected with a `resource-limit` issue whose resource is `filled-cells`. It replaces `sheet-cells` and `local-paged-cells`.
  - Another user's edit is never refused for this limit.
  - In `@sheetwrite/wasm`, `CellStore.setStorageLimits` and `isLocalPaged` are gone. The engine chooses how it stores a sheet, and `storedCells()` counts the filled cells.

- [#2429](https://github.com/chh-ay/sheetwrite/pull/2429) [`bf70d13`](https://github.com/chh-ay/sheetwrite/commit/bf70d130e91532d6e4023d27a17ee56a495bb8ff) Thanks [@chh-ay](https://github.com/chh-ay)! - Protected ranges, and the keys, headers and languages of columns, follow their cells when somebody changes an XLSX file in Excel or LibreOffice. If a row is inserted there, the lock is on the same cells when Sheetwrite opens the file again. Before, it stayed on the old address, so other cells were locked and the right ones open. Sort keys, view filters, long lists of choices and PivotTables that only Sheetwrite knows follow, too.
  
  - A sheet copied in Excel is locked like the one it comes from.
  - If the cells of a protected range were deleted, a warning names it.
  - After sorting, a protected range stays in its place, as in Sheetwrite itself.
  
  For this, Sheetwrite writes hidden names such as `_sheetwrite_marks_1a2b_1` into the file. Excel's Name Manager doesn't show them. If they are gone, everything stays on its old address, and a warning says which protected ranges to check.

- [#2196](https://github.com/chh-ay/sheetwrite/pull/2196) [`7162df6`](https://github.com/chh-ay/sheetwrite/commit/7162df6808ef0ccb415a87eeed1b754627d3f175) Thanks [@chh-ay](https://github.com/chh-ay)! - Notes, links, merged cells and protected ranges always follow their cells, and undo puts them back exactly, also after someone else has inserted, deleted or moved rows and columns. Before, undoing a deleted note could put it on another row.
  
  **What you have to change:**
  
  - `ProtectedRange` and `CellHyperlink` have `ranges`, a list, in place of `range`. Write `ranges: [range]`. When a part of a link's cells moves away, or a row out of the middle of a protected range, it stays one link or range with several areas.
  - `CellHyperlink` has no `style`. Format the cells of the link instead; without a format of their own they look like a link, as before.
  - The target of a link keeps its address when rows, columns or cells are inserted, deleted or moved, as in Excel. It used to follow its cells. The link itself still moves with its own cell. A link whose target ends up past the sheet's last row or column stays, but can't be followed.
  - A link to a sheet that is removed stays, with `target: { kind: "broken" }`. It used to disappear.
  - Lists of links and protected ranges are in the order of their IDs.
  
  A merge that loses all its cells but one goes away, as in Excel.
  
  **Old workbooks still open when they have more than today's limits allow.** This is what happens to it:
  
  - **Left out, because it shows nothing:** a merge of one cell, and an empty note.
  - **Kept as it is:** a sheet name that Excel wouldn't take, a sheet id of any length, a note of more than 32,767 characters, and a label or `permissionKey` of more than 255 characters or with a line break. Only a new edit with such a text is refused.
  - **Changed:** half of a character, such as a cut-off emoji, becomes `�`. A link or protected range with one `range` gets `ranges`, and a link loses its own `style`: it looks like a link again, unless its cells have a format.
  - **In an XLSX file:** a note that is too long is cut, with a warning. A sheet name that Excel wouldn't take still stops the export, and the error names the sheet.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotCharts made in Excel open as charts over their pivot. They follow the pivot's filters, sorting and source, can be edited, keep Excel's colors and combo types, and export as PivotCharts again. A chart can show a pivot on any sheet, not only its own (`ChartDefinition.pivot`), and the new `pivotSeries` gives single series of such a chart their own format, which stays with its item. Exporting a snapshot with a chart over a pivot now writes the chart's values; before, only an export from a grid or a store did.

- [#2425](https://github.com/chh-ay/sheetwrite/pull/2425) [`e04a9d2`](https://github.com/chh-ay/sheetwrite/commit/e04a9d21121aa443b9d5ef937efd570c4ec6093f) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot's filter at "(All)" counts every row, also those with a new item. Before, it was a list of the items of that moment: a new product was left out of the totals, and the filter showed "(Multiple Items)", though nobody had changed it ([#2417](https://github.com/chh-ay/sheetwrite/issues/2417)).
  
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

- [#2162](https://github.com/chh-ay/sheetwrite/pull/2162) [`decbec3`](https://github.com/chh-ay/sheetwrite/commit/decbec30aba955af8858061de6d816906eabb841) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** a cell can no longer hold a value of kind `"ref"`. Write a formula that names the other cell instead. A formula shows the same value, and it becomes `#REF!` when the row it names is deleted, as in Excel, where a `"ref"` cell went empty.
  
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

- [#2290](https://github.com/chh-ay/sheetwrite/pull/2290) [`764e594`](https://github.com/chh-ay/sheetwrite/commit/764e5943c4575830ffc96d07efc402f53344f2b5) Thanks [@chh-ay](https://github.com/chh-ay)! - **A large document that was saved opens again, as long as the memory has room for it.** Until now a workbook could grow past a size limit that was checked only when it was opened, so it was saved without a word and then refused. About 7,000,000 filled cells were enough (512 MiB of JSON), and people working together could reach the other limits sooner.
  
  - `createGrid` with a `snapshot` and `SheetwriteStore.fromSnapshot` apply `maxSheets`, `maxMetadataEntries`, `maxSerializedBytes` and `maxFilledCells` only when you set them. If you open documents of people you don't know, set the ones you relied on. `validateWorkbookSnapshot` keeps its defaults.
  - Opening is faster: 8,000,000 numbers in under 2 seconds instead of about 5, on a fast laptop. For this, opening no longer looks for getters in cells, symbol keys and named fields of arrays. Data from `JSON.parse` or IndexedDB never has them, so only an app that builds such a snapshot in its own code notices. `validateWorkbookSnapshot` still refuses them.
  - A document that needs more memory than is left is refused before it is opened, and the other open workbooks go on. A large one opens in a second engine first to find out, which then ends.
  - `replaceSnapshot` applies the `snapshotResourceLimits` that the store was created with. Before, it ignored them.
  - After a sync conflict, the server's copy of the document is taken whatever its size. It was refused from 32 MiB on, about 430,000 cells.
  - When a workbook with more than 25,000,000 filled cells opens, the grid's `data-problem` event says so with the new code `above-cell-limit`. Edits that add cells are refused until others are cleared.
  - An XLSX file can have 25,000,000 filled cells instead of 4,194,304 cells (`maxCells`), and one with more is refused while it is read, not after.

- [#2143](https://github.com/chh-ay/sheetwrite/pull/2143) [`c542079`](https://github.com/chh-ay/sheetwrite/commit/c5420798e4c337d1fcb97a7c31b09c393ad5c4ae) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** a sheet can no longer be larger than Excel's, 1,048,576 rows by 16,384 columns. `maxRowsPerSheet` and `maxColumnsPerSheet` still lower the limit, but a higher value is refused when you set it: formulas can't name the cells past Excel's last row and column. If your data has more rows, split it over several sheets, or use a paged data source that filters on the server.

- [#2401](https://github.com/chh-ay/sheetwrite/pull/2401) [`6878a0d`](https://github.com/chh-ay/sheetwrite/commit/6878a0dd7199f0cfb499026439be34bb83508bf3) Thanks [@chh-ay](https://github.com/chh-ay)! - **An array formula or a pivot table that runs past a sheet's last row or column calculates whole, as in Excel.** Until now it showed `#SPILL!` there. It still does past row 1,048,576 or column XFD, or where a cell is in the way.
  
  - Formulas that read the array and XLSX export get all of its values. A grid whose sheet has fewer rows than the array shows the part that fits.
  - Adding rows or columns at the end of a sheet no longer calculates every formula of the workbook. With 100,000 formulas it takes a fraction of a millisecond in place of 6 ms.
  - All array formulas and pivot tables of a workbook together can fill 8,388,608 cells, eight full columns, instead of two. Past that, a formula still shows `#NUM!`.

- [#2327](https://github.com/chh-ay/sheetwrite/pull/2327) [`4ba0d1b`](https://github.com/chh-ay/sheetwrite/commit/4ba0d1b4253c206b24b32a27c439367fce8d6a25) Thanks [@chh-ay](https://github.com/chh-ay)! - A style has Excel's properties, names and units, and the cells of XLSX files keep all of it: theme colors with their tint, all 13 border styles, superscript, a font's family and character set, the reading order, and whether a cell is locked or hides its formula. Before, a file lost them when it was opened and saved.
  
  - **Off stays off.** In a bold column, the Bold button can turn bold off for a cell. The same goes for italic, underline, strikethrough and wrap, also after saving, in XLSX files and after undo.
  - **A cell's format is whole, as in Excel.** A cell shows its own format, else its column's, else the workbook's `plainStyle`, and never a mix. So a later change of a column's format doesn't reach cells that have their own. `styleRange` and the ribbon start from what a cell shows, so making a cell bold keeps its column's fill.
  - **A column of an XLSX file has the number format that the file gives it,** as in Excel. Before, it took the format that all its formatted cells had. With one cell in `0.00%`, typing 5 into an empty cell below it showed a percentage; now it shows 5.
  - **Dates and amounts from XLSX files look as in Excel.** A file names Excel's built-in formats only by number, and 15 of them had another format here or none. The short date, for example, showed 12-24-26 and now shows 12/24/2026.
  - **The cell editor shows text where the cell does.** In a tall row it was always in the middle, also over text at the top.
  - **Wrong styles are refused** with a message that names the field, such as "style.bold doesn't exist. In a style, it is font.bold."
  
  **Breaking:** the type `CellStyle` is gone; use `Style`. Sizes are in points, not pixels.
  
  ```ts
  // Before
  grid.styleRange(range, {
    bold: true,
    fontFamily: "Georgia",
    fontSize: 16,
    color: "#1f3a5f",
    backgroundColor: "#eef1f5",
    align: "right",
    verticalAlign: "middle",
    wrap: true,
    textRotation: 45,
    numberFormat: "0.0%",
    border: { all: { color: "#cccccc", width: 1 }, bottom: { color: "[#111111](https://github.com/chh-ay/sheetwrite/issues/111111)", width: 2 } },
  });
  
  // After
  const thin = { style: "thin", color: "#cccccc" } as const;
  grid.styleRange(range, {
    font: { bold: true, name: "Georgia", size: 12, color: "#1f3a5f" },
    fill: { solid: "#eef1f5" },
    alignment: {
      horizontal: "right",
      vertical: "center",
      wrapText: true,
      rotation: { degrees: 45 },
    },
    numberFormat: { code: "0.0%" },
    borders: { left: thin, right: thin, top: thin, bottom: { style: "medium", color: "[#111111](https://github.com/chh-ay/sheetwrite/issues/111111)" } },
  });
  ```
  
  **Breaking:** text is at the bottom of its cell, as in Excel. It was in the middle. To have the old look, set it once:
  
  ```ts
  const workbook: Workbook = { ...rest, plainStyle: { alignment: { vertical: "center" } } };
  ```
  
  **Breaking:** 0.9.0 doesn't open workbooks, edits or version histories that 0.8 or older saved. Save each workbook as an XLSX file with 0.8 and open that file. Values, formulas, rules, charts, PivotTables and nearly all formats come along. These don't: the format of column headers (`headerStyle`) and number formats in conditional formats, which the import's warnings name, and colors that aren't written as `#rrggbb`, such as `red`, which 0.8 leaves out of the file without a warning. A border of width 3 gets width 2, and a date column without a number format now shows dates. Keep the old workbook until you have looked at the new one. `schemaVersion` in a snapshot is now `2`; one with `1` is refused with a message that says this.
  
  **Also breaking:**
  
  - `getCell(...).style` is `null` for a cell without a format of its own. It was `{}`.
  - `getFocusCellStyle()`, the `styles` of `getVisibleWindow()` and custom cell renderers give a `PaintedStyle`: what the grid paints, with colors as `#rrggbb` and sizes in pixels.
  - `grid.actions.setFontSize(size)` takes points. `setVerticalAlign("middle")` is `setVerticalAlign("center")`, and `setTextRotation(45)` is `setTextRotation({ degrees: 45 })`.
  - Colors are `#rrggbb`; other CSS colors are refused.
  - `sanitizeCellStyle` and `isCellFontFamily` are gone. The engine checks every style, and a font name can be any text of up to 31 characters.
  - `CellAlign`, `CellVerticalAlign`, `CellTextRotation` and `CellUnderline` are now fields of `Alignment` and `FontStyle`. `CellBorders` is `Borders`, `CellBorder` is `Border`, `CellPatternStyle` is `PatternStyle`, and `CellGradientFill` is `Gradient`.

- [#2190](https://github.com/chh-ay/sheetwrite/pull/2190) [`c5cc8fb`](https://github.com/chh-ay/sheetwrite/commit/c5cc8fb42162613cd163a71b2ffbd885eb291860) Thanks [@chh-ay](https://github.com/chh-ay)! - Table references work as in Excel, when typed and in XLSX files.
  
  - `=SUM(Sales)`, `=Sales[#All]`, `=SUM(Sales[[Q1]:[Q4]])`, `=Sales[[#This Row],[Price]]` and combined sections such as `[[#Headers],[#Data],[Price]]` calculate. `=Sales[@Price]` also works in a cell beside its table.
  - An exported file spells table references as Excel saves them, for example `Sales[[#This Row],[Price]]` for `[@Price]`, and an import shows them as Excel does.
  - A table header may hold any character.
  - **Breaking:** in a formula, a column name needs `'` before each `[`, `]`, `#`, `'` and `@`, as in Excel: `=SUM(Sales[It's])` is now `=SUM(Sales[It''s])`. After `@`, a name with a `:` or such a character needs its own brackets: `=[@Time: start]` is now `=[@[Time: start]]`. The formula bar offers the right spelling for the old one.
  - Defined names follow a table or column that is renamed.
  - **For code that calls the engine directly:** `formulasToXlsx`, `formulasFromXlsx` and `formulasForXlsxExport` take an optional last argument, `{ names, holder }`, with the names of the workbook's tables and the table that holds the formulas. `convertXlsxFormulas` and `exportXlsxFormulas` take both as required arguments.

- [#2230](https://github.com/chh-ay/sheetwrite/pull/2230) [`0358ba6`](https://github.com/chh-ay/sheetwrite/commit/0358ba65db51f2b4e588a0c76771de9380bd8ebc) Thanks [@chh-ay](https://github.com/chh-ay)! - Texts sort and compare in the order Excel puts them, in every script: the sheet's sort, `SORT`, `<`, `>`, sorted lookups, and the lists of filters, slicers and pivots.
  
  - Accents decide only between texts with the same letters, so `Ärger` stands between `Arger` and `azur`, not after `zebra`.
  - Hyphens and apostrophes decide last, also in formulas.
  - `=`, `XLOOKUP`, `XMATCH`, `COUNTIF`, `SUMIFS`, `UNIQUE`, `GROUPBY`, `SWITCH` and the database functions call two texts equal when Excel does: `straße` and `strasse`, or `é` written as one character or as two.
  
  **Upgrade:** sorted results change for texts with accents, signs, hyphens or letters outside English. `UNIQUE`, `GROUPBY` and `COUNTIF` can count texts together that they kept apart before. To keep such texts apart, compare them with `EXACT`.

- [#2303](https://github.com/chh-ay/sheetwrite/pull/2303) [`6611e20`](https://github.com/chh-ay/sheetwrite/commit/6611e20c912951da6021b08b6c11d0cbd11ca65e) Thanks [@chh-ay](https://github.com/chh-ay)! - **Large workbooks with charts or pivot tables open with much less memory.** Until now a single chart, pivot table or slicer sent all cells of the file through JavaScript when it was opened with File > Open. Now they stay in the engine, as they already did for other files. Workbooks with a data model still take the slower way.
  
  File > Open no longer refuses a workbook because its snapshot would be longer than 512 MiB as JSON text. `maxTotalUncompressedBytes` still limits the unpacked file, and `fromXlsxWorkbook` keeps both limits.
  
  - `XlsxSourceDependency.digest` is optional. A file that was opened with File > Open has no fingerprint of its cell values. If you export a snapshot of it without its store, charts and pivot tables that Sheetwrite keeps but can't show are left out, with a warning; export the store or the grid instead. `fromXlsxWorkbook` followed by `toXlsxWorkbook` keeps them as before.
  - A store trusts the kept parts of a saved document. If you change cells in a saved document outside a store, remove `workbook.xlsxSource` from it, or a kept chart can show its old values in Excel.

- [#2249](https://github.com/chh-ay/sheetwrite/pull/2249) [`cb5c15e`](https://github.com/chh-ay/sheetwrite/commit/cb5c15edd36ca641805210a04e51f3f93b84a582) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes the cells of an open workbook straight from the engine, a few rows at a time. A large workbook takes about half the time, and the page keeps reacting while the file is made. Exporting a `WorkbookSnapshot` takes longer than before, because it is opened as a workbook first: if you have the store, pass that to `toXlsxWorkbook`. Users and your app can go on editing meanwhile: the file has the workbook as it was when the export started writing, also when it is read as a stream.
  
  A file has more of what the grid shows:
  
  - An export waits for functions and data model rows that are still loading. Before, their formulas and pivot tables could be missing their values.
  - A plain `WorkbookSnapshot` is exported with the results of its formulas.
  - A pivot table's cells are its current output alone. Before, rows of an older, longer output could stay below it, and the label in its corner was missing.
  - A formula whose text result reads like an error, such as `"#VALUE!"`, stays a text.
  
  **Breaking:** the options `compression` and `resourceLimits.maxSharedStrings` are gone. Every export gives the same bytes in every runtime, as `"deterministic"` did, and is faster than `"native"` was. `resourceLimits.maxOutputBytes` counts the bytes of the finished file, and `maxTotalUncompressedBytes` and `maxEntryUncompressedBytes` count what the file unpacks to. An export from a grid isn't refused any more because its snapshot would be too large.

- [#2391](https://github.com/chh-ay/sheetwrite/pull/2391) [`4cbe5f0`](https://github.com/chh-ay/sheetwrite/commit/4cbe5f0f365ab21e4753c816bc2e3e5463996698) Thanks [@chh-ay](https://github.com/chh-ay)! - Saving an XLSX file keeps more, and its warnings say what to do.
  
  - A workbook with more cell formats than Excel can open keeps 63,950 of them. The other cells keep only their number format and protection, and a warning says so. Before, saving stopped with an error above 65,536 formats, and Excel repaired files above about 64,000.
  - Conditional formats keep their number format when a file is saved.
  - Opening a file with named cell styles, such as Good, gives a warning: the cells keep their look but no longer follow the style.
  - A warning says in a sentence what was lost, and gives no internal names.
  - The command `inspect --json` has `message`, a whole sentence, instead of `name` under `notRead`.

### Patch Changes

- [#2326](https://github.com/chh-ay/sheetwrite/pull/2326) [`317f60f`](https://github.com/chh-ay/sheetwrite/commit/317f60f5776cca9dde88335bf71a8f91aad01e77) Thanks [@chh-ay](https://github.com/chh-ay)! - A saved formula gets the array mark wherever Excel needs it to keep all its values. `=SUMPRODUCT(IF(A1:A5>2,1,0))` was saved without it, and Excel then showed 0 instead of 3. The same goes for `=SUM(Double(Prices)*2)`, with `Double` as a name for a `LAMBDA`, and for functions that Sheetwrite doesn't know.
  
  In a file from an older Excel, `@` now stands where Excel shows it, also inside `LET` and `LAMBDA` and before `IF` and `CHOOSE`. `=INDEX(A1:A5,2)` no longer gets one.

- [#2326](https://github.com/chh-ay/sheetwrite/pull/2326) [`317f60f`](https://github.com/chh-ay/sheetwrite/commit/317f60f5776cca9dde88335bf71a8f91aad01e77) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula that calculates with a name for several cells keeps its result in Excel and when Sheetwrite opens the file again. `=SUM(Prices*2)`, with `Prices` as `A1:A5`, is saved as an array formula, as `=SUM(A1:A5*2)` already was; before, Excel took only one of the prices. The same goes for names of a `LET` inside another function, and for a `LAMBDA` that is called with several cells or gets them from `BYROW` or `BYCOL`, and for a name for an array: `=SUM(LARGE(Prices,Top))`, with `Top` as `{1,2}`, keeps both values. `=@Prices` is saved the way Excel writes it.

- [#2291](https://github.com/chh-ay/sheetwrite/pull/2291) [`54c03cc`](https://github.com/chh-ay/sheetwrite/commit/54c03cc8c8059c05abf16b54cbc6dc81d404d892) Thanks [@chh-ay](https://github.com/chh-ay)! - A cell of an XLSX file no longer takes the fill, font, borders, number format or alignment of its column when its own format has none, as in Excel. Black text on a cell without a fill, for example, was unreadable in a column with a black fill, and was saved like that.
  
  The export warns when it writes a typed `#GETTING_DATA` as `#N/A`, because an XLSX file can't hold that error.

- [#2298](https://github.com/chh-ay/sheetwrite/pull/2298) [`4b27b1b`](https://github.com/chh-ay/sheetwrite/commit/4b27b1b5932528141f2365d90a3f1ae16cb43185) Thanks [@chh-ay](https://github.com/chh-ay)! - `.xlsx` files with charts open faster, most of all large ones: each chart is now checked by itself, not together with every column of the workbook. In a workbook with a dashboard, the charts on worksheets are now editable. Before, they were only kept in the file.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export collapses only the PivotTable items that are collapsed. Before, one collapsed item collapsed every item of its field in Excel.

- [#2314](https://github.com/chh-ay/sheetwrite/pull/2314) [`fa88c91`](https://github.com/chh-ay/sheetwrite/commit/fa88c91e307824950967c0fb817d0660ce635a3e) Thanks [@chh-ay](https://github.com/chh-ay)! - The number format alone decides how a cell reads what is typed, as in Excel. Before, a column's `type` decided too, and the two could disagree: a `text` column was General for Excel, and a `date` column without a format showed plain numbers.
  
  - A cell or column in the Text format `@` keeps `007` as text, typed or pasted as plain text. It opens in the editor as `007`, without an apostrophe.
  - Plain text from another app lands as if typed: each cell keeps its own font, fill and number format. Before, the paste cleared them. One difference from typing and from Excel stays: a formula from another app is stored as text and never runs.
  - A typed percentage, amount or date gets its format in every General cell.
  - An XLSX file keeps a column's number format when one of its cells has another one. Before, the column lost it, and its empty cells became General.
  - A column's filter menu offers Text, Number or Date Filters by the rule we recorded in Excel: the kind with the most cells wins. Before, a value in many cells counted once, TRUE and FALSE counted as text, and so did errors.
  
  **Breaking:** a column has no `type`, and the type `CellFormat` is gone. A column that still has one is refused with a message that says what to use. Workbooks and XLSX files that 0.8 saved are converted when they're opened: a `text` column gets the format `@` and a `date` column `m/d/yyyy`, if they had none. A `text` column with another format, such as `0.00`, now reads `007` as a number.
  
  ```ts
  // Before
  columns: [
    { key: "code", header: "Code", width: 80, type: "text" },
    { key: "day", header: "Day", width: 100, type: "date" },
  ]
  data: { rowCount: 1, columns: { code: ["007"], day: ["2026-01-15"] } }
  // After
  columns: [
    { key: "code", header: "Code", width: 80, numberFormat: "@" },
    { key: "day", header: "Day", width: 100, numberFormat: "m/d/yyyy" },
  ]
  data: { rowCount: 1, columns: { code: ["007"], day: ["2026-01-15"] }, columnTypes: { day: "date" } }
  ```
  
  - **Texts that are numbers or dates:** `columnTypes` of the data or the `DataSource` names their columns, as `"number"` or `"date"`. A column of numbers doesn't need it. Any other word is refused with a message.
  - **The simple columns of the framework adapters** keep `type`, as `"number"`, `"date"` or `"text"`. Use `"number"` with a `numberFormat` instead of `"currency"`, and leave `"general"` out.
  - **`parseCellEntry(text, numberFormat, locale)`** no longer takes a type, and `getCellInput()` returns the cell's `numberFormat` in place of `format`.
  - **`store.loadPage(sheet, page, protect, columnTypes)`** takes the page as one value, `{ start, columns, rows }`, the same one a `DataSource` returns.
  - **On a phone,** the editor always opens the full keyboard, since any cell can take a formula. It showed the number pad in `number` and `currency` columns.

- [#2416](https://github.com/chh-ay/sheetwrite/pull/2416) [`d56431c`](https://github.com/chh-ay/sheetwrite/commit/d56431cc4ead81df586e54707b8c2bc7e281a30a) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook whose table header was typed over in 0.8.1 is repaired when it opens. 0.8.1 changed only the cell, and Excel called the exported file damaged. The column takes the cell's text now, formulas follow, and a warning names each column. An empty header cell gets the column's name. Formulas such as `=[@Units]*2` in files from 0.8.1 work again, too.

- [#2201](https://github.com/chh-ay/sheetwrite/pull/2201) [`27742d1`](https://github.com/chh-ay/sheetwrite/commit/27742d1a52dac9f612f937574237b57faf76fd80) Thanks [@chh-ay](https://github.com/chh-ay)! - Exporting a workbook no longer stops the engine when a cell holds a formula with hundreds of nested brackets. Excel refuses such a formula, so the file gets the cell's value, with a warning that names the formula.

- [#2420](https://github.com/chh-ay/sheetwrite/pull/2420) [`6b942bf`](https://github.com/chh-ay/sheetwrite/commit/6b942bf0be322e961aeb504ebf192bba82c60d95) Thanks [@chh-ay](https://github.com/chh-ay)! - Dates in Japanese, Chinese and Korean workbooks stay dates. Excel saves some of their formats only as a number (27 to 36 and 50 to 58). Sheetwrite showed such a date as a plain number and lost its format when it saved the file. Now it shows the date as English Excel does, and a cell keeps the number of its format. The import warns about a number that has no format, and keeps it, too.
  
  If something in the hidden sheet with Sheetwrite's own data can't be read, only that entry is left out, and a warning names it. Before, one such entry lost everything in that sheet: the headers and keys of the columns, their languages, protected ranges and dashboards. A warning about lost protection always comes, also after the 64 that an import gives at most, and says in `lost` what is affected.
  
  Validation rules that Excel's format can't hold come back from that sheet when Sheetwrite opens the file again: checkboxes, lists that also take other values, and lists of more than 255 characters. If another program has saved the file in between, the long lists are left out and named in a warning, because their cells may have moved. A rule that somebody deleted in Excel stays deleted, and a file no longer fails to open because a protected range ends below its last row.
  
  After another program has saved the file, Sheetwrite takes more care with its own data. Notes, links, conditional formats and row groups that were all deleted there no longer come back. The columns of a table find their IDs by name, so a relationship in the data model still joins the right columns when a column was inserted or moved. Protected ranges stay on the cells they had, also in a sheet that Excel protects itself, and a warning names them, because the cells may have moved.

- [#2217](https://github.com/chh-ay/sheetwrite/pull/2217) [`c837dfc`](https://github.com/chh-ay/sheetwrite/commit/c837dfcbe83e7e58eaeecf6961b0c38d3f96d853) Thanks [@chh-ay](https://github.com/chh-ay)! - The grid shows numbers and dates with the same rules as `TEXT`, Find and CSV files, and more number formats look as they do in Excel:
  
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

- [#2431](https://github.com/chh-ay/sheetwrite/pull/2431) [`b331855`](https://github.com/chh-ay/sheetwrite/commit/b331855d2fb27fabec562c6a1f3bea2117dd9513) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX files open when they name the sheet's last row and last column without content there. LibreOffice writes such a file after you delete a row and a column in a workbook from Excel; the import refused it with `maxLogicalCellsPerSheet`. A rule or a list on a whole column, together with a format or width for all columns, opens too.
  
  A sheet with all 1,048,576 rows has room for 4,095 columns. Widths, formats and rules of empty cells past that are left out, and `onWarning` says so. Protected ranges keep their place before all of these; if one still needs more cells than a sheet has, `onWarning` names it.

- [#2405](https://github.com/chh-ay/sheetwrite/pull/2405) [`f21ddc1`](https://github.com/chh-ay/sheetwrite/commit/f21ddc19f2a0c4a3d12584f777fb9fb6ea19a334) Thanks [@chh-ay](https://github.com/chh-ay)! - Large tables that only Excel's data model holds are read with all their values. Before, some values could be read as blank, from about 50,000 rows on: totals were wrong, and after saving, Excel couldn't use the data model of the file any more. A table whose rows can't be read is now reported when the file is opened, and Excel's data model stays in the file unchanged.

- [#2416](https://github.com/chh-ay/sheetwrite/pull/2416) [`d56431c`](https://github.com/chh-ay/sheetwrite/commit/d56431cc4ead81df586e54707b8c2bc7e281a30a) Thanks [@chh-ay](https://github.com/chh-ay)! - Two spellings are the same name where they are in Excel. For tables, columns and defined names, `Maße` and `Masse` are one name now, and `µm` with the Greek letter is another name than with the micro sign. For sheets only the letter case is ignored. A sheet's name stays as it was typed, so a workbook with two sheets `Café`, one with `é` as two characters, keeps both.
  
  `LET` takes names with letters of every script, as `LAMBDA` already did: `=LET(größe,2,größe+1)` gives 3. In both, only the letter case is ignored, so `größe` and `GRÖSSE` are two names there. A name in `LET` with a dot is refused, as in Excel.
  
  Names can also contain the marks that some scripts need, for example `តម្លៃ`, `मूल्य` and Thai words with a tone mark. Emoji are allowed, too, and symbols such as `€` after the first character. This holds for names in formulas, defined names and tables.
  
  A name stays as it was typed or saved. Until now, a table's name with accents as separate characters was changed, and a workbook with such a column or defined name was refused.

- [#2326](https://github.com/chh-ay/sheetwrite/pull/2326) [`317f60f`](https://github.com/chh-ay/sheetwrite/commit/317f60f5776cca9dde88335bf71a8f91aad01e77) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula from an older Excel with a name for several cells gives the same result as in Excel. `=Prices`, with `Prices` as `A1:A5`, takes the cell in its own row, and `#VALUE!` in a row without one; before, it filled the cells below it or gave `#SPILL!`. Sheetwrite shows such a formula as Excel does, `=@Prices`. A name for an array such as `{1,2}` gives one value in the same way. `=SUM(Prices)`, array formulas and formulas that Excel marks as dynamic stay as they are.

- [#2497](https://github.com/chh-ay/sheetwrite/pull/2497) [`cb28a25`](https://github.com/chh-ay/sheetwrite/commit/cb28a25761fdb134933cc324f9e3320f0ba7b29f) Thanks [@chh-ay](https://github.com/chh-ay)! - A saved XLSX file keeps defined names that are spelled like a function. `=MAX(Rate,1)` with a name `Rate` was written as if `Rate` were the function RATE, and Excel showed `#VALUE!` without a message. Files that were saved like that open correctly in Sheetwrite; save them again to repair them for Excel.
  
  If you call the engine yourself: `exportXlsxFormulas` takes the workbook's defined names after the table, as a list (`[]` without names), and `formulasForXlsxExport` takes them as `definedNames`.

- [#2303](https://github.com/chh-ay/sheetwrite/pull/2303) [`6611e20`](https://github.com/chh-ay/sheetwrite/commit/6611e20c912951da6021b08b6c11d0cbd11ca65e) Thanks [@chh-ay](https://github.com/chh-ay)! - A number shows the same text everywhere. `getCellText`, Find, filter lists, the CSV export with `content: "displayText"` and Excel's filter lists in XLSX files skipped a number format in a column's `cellStyle`: with `cellStyle: { numberFormat: "0%" }`, the grid painted `50%` and `getCellText` gave `0.5`. Dragging a date down counts the days when only its column has the date format. Format Cells opens with the fonts, fills and alignment that a cell has from its column, and Recommended PivotTables knows a column as dates by its number format.
  
  **Breaking:** a column's number format has one place, `numberFormat`. Its `cellStyle` can't hold one any more. Saved workbooks and saved edits are converted when they're read.
  
  ```ts
  // Before
  { key: "share", header: "Share", width: 80, type: "number", cellStyle: { numberFormat: "0%", bold: true } }
  // After
  { key: "share", header: "Share", width: 80, numberFormat: "0%", cellStyle: { font: { bold: true } } }
  ```

- [#2228](https://github.com/chh-ay/sheetwrite/pull/2228) [`02aee12`](https://github.com/chh-ay/sheetwrite/commit/02aee1276a1993c35d23454cd6dead0e6b4359bd) Thanks [@chh-ay](https://github.com/chh-ay)! - **Merges that overlap don't stop a workbook from opening any more.** Before, it was refused with "Merged regions may not overlap". Now the first of the merges stays, each later one that overlaps a merge that stays is left out, and no cell loses its content. `validateWorkbookSnapshot` names the merges it left out in `repairs`, and opening the file logs them.
  
  Reading and writing an `.xlsx` file work the same way: a merge that overlaps is left out, and `onWarning` names it. Before, the whole file was refused. Exporting a snapshot whose table had one row left for its header and its totals now warns about the corrected table too.
  
  An edit that would make merges overlap is still refused.

- [#2270](https://github.com/chh-ay/sheetwrite/pull/2270) [`7f3b1b8`](https://github.com/chh-ay/sheetwrite/commit/7f3b1b84981c23bda039ce2f43d13e35ec35792c) Thanks [@chh-ay](https://github.com/chh-ay)! - When two spilled arrays want the same cell, the one that held it first keeps it, as in Excel, and the workbook remembers that. Before, the winner depended on what your copy had calculated last. With `=SEQUENCE(1,3)` in A8 and then `=SEQUENCE(3)` in B6, a saved workbook could open with other values than it was saved with, and two people could see different ones.
  
  - Undo and redo bring the earlier array back, and inserted, deleted, sorted and moved cells take the choice along.
  - XLSX files keep it too, in the range that Excel saves with each array.
  - Someone's Delete no longer gets lost when another person's array has meanwhile spilled into the deleted cells. Before, sync refused it, and the workbook had to be reloaded without the unsent edits.
  - The sheet has the new list `spillHolders`, and the document the new operation `setSpillHolders`. An edit adds the operation by itself where it is needed, so a host only has to store and forward it like the others. A transaction can therefore hold one operation more per sheet than the edit you sent, which matters if your server sets its own limit.
  
  **Upgrade:** a workbook saved before has no such list. If two arrays in it want the same cell, the formula that comes first in the sheet, row by row, gets it. Everyone who edits a document together needs this version, because an older one refuses the new operation.

- [#2207](https://github.com/chh-ay/sheetwrite/pull/2207) [`440d060`](https://github.com/chh-ay/sheetwrite/commit/440d060b2568e80f2ad1308ccb3ac5bf78df869f) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts over a pivot, dashboard pivots and their XLSX export now find the value field of every cell when the pivot has several values before its column field or on rows. Before, a chart limited to one value could plot another value's columns, and cells could show another value's number format. Blank lines after items and a field's own subtotals no longer add points to such a chart.

- [#2169](https://github.com/chh-ay/sheetwrite/pull/2169) [`d629143`](https://github.com/chh-ay/sheetwrite/commit/d629143a4d6cc3dbcf7db18e5ed99caa1744a73d) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot table with a report filter and no row field no longer stops the engine. That also happened when the source column of the only row field was deleted. Pivots without a row field have Excel's layout: with a column field and one value, the value's name is beside the numbers and the last column is "Grand Total"; with only a column field, the item names show without an empty row below. `getPivotResult` also returns `reportCols`, the columns of the report below its filter rows, because those rows can be wider.

- [#2113](https://github.com/chh-ay/sheetwrite/pull/2113) [`5767541`](https://github.com/chh-ay/sheetwrite/commit/57675417c60e8ba3df2531486d5ac18f3520897f) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import no longer drops part of a query. A replacement value, culture, sort order, column list or any other argument that a saved query cannot hold now keeps the query as text and names the function in `unsupported`. Before, the query was imported without it and could give other rows than Excel.
  
  More queries import: two columns that swap names, a join after a rename, a group total named after a renamed column, a filter on a logical column (`each [Paid]`), and joins to queries with names such as `type` or `[#1](https://github.com/chh-ay/sheetwrite/issues/1) rates`.
  
  - `PowerQueryImport` has a new `losses` list. It names imported queries that refresh differently in Sheetwrite than in Excel, for example a whole-number column, which Excel rounds. XLSX import reports each as a `query-loss` warning. A custom Power Query codec may leave the list out.
  - Query filters have a new predicate, `{ kind: "isTrue", column }`, written `Paid is true` in the query panel.
  - CSV and JSON sources may start with a byte order mark, which Excel's "CSV UTF-8" format writes.
  - Semi and anti joins export as `Table.NestedJoin`, so Excel returns only the columns of the kept side.
  
  Two results change to match Excel:
  
  - `onError: "null"` also turns errors that the column already had into null.
  - Mixed values in keys, `min` and `max` order as dates, date/times, numbers, logicals, then texts.

- [#2421](https://github.com/chh-ay/sheetwrite/pull/2421) [`7543c26`](https://github.com/chh-ay/sheetwrite/commit/7543c269b93e921efd0f572e22e69295932cc61c) Thanks [@chh-ay](https://github.com/chh-ay)! - Power Query import and export report more of what differs from Excel:
  
  - A query that joins a missing query, or that has a step which can't run, exports as an error with the reason. Before, the export left out the join, so Excel showed rows that the join would have removed.
  - Import names a type conversion that Excel does in another way in `losses`, as the export already did. For example, Excel reads the text `1,234.50` as a number, and Sheetwrite gives a conversion error.

- [#2287](https://github.com/chh-ay/sheetwrite/pull/2287) [`3b6525b`](https://github.com/chh-ay/sheetwrite/commit/3b6525bf897f78dc99ac47f1074fad028dacc1f1) Thanks [@chh-ay](https://github.com/chh-ay)! - An exported `.xlsx` file with both a data model and a table filled by Power Query opens in Excel again. Before, the export could leave out the connection that fills the table, and Excel refused the file.
  
  If the export can't write that connection, the table is saved as values and `onWarning` reports it with the code `query-loss`.

- [#2494](https://github.com/chh-ay/sheetwrite/pull/2494) [`597600e`](https://github.com/chh-ay/sheetwrite/commit/597600e804aa9d6127f518a74705eae524f4fad4) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening and saving an `.xlsx` file keeps the sort that was made with a sheet's filter buttons. Excel stores it inside the filter, and it was dropped without a warning. It follows inserted and deleted rows and columns. A sort that can't be read, or whose key column was moved away, is reported.

- [#2480](https://github.com/chh-ay/sheetwrite/pull/2480) [`9ca7489`](https://github.com/chh-ay/sheetwrite/commit/9ca74892b9d38107b65b3d0821ef121828893269) Thanks [@chh-ay](https://github.com/chh-ay)! - A table stays when its last rows are deleted by several people, each of whom deleted only some of them. It keeps its header, its name and its pivot tables, and the document opens again. Before, the table disappeared, and a saved document with a pivot table over it couldn't be opened any more.
  
  - A formula such as `=SUM(Sales[Amount])` keeps the table's name. While the table has no row, it counts as one blank row, as in Excel: the sum is 0.
  - Every table in Excel has a row for data, so an XLSX file gives it the empty row below the header. If that row isn't empty, or the table has a totals row, the table is left out of the file, and a warning names it.
  - A document with a pivot table whose source table is gone opens now, and the pivot table shows that it has no source.
  - Undoing the deletion of a whole table also gives a pivot table on the same sheet its source back.

- [#2127](https://github.com/chh-ay/sheetwrite/pull/2127) [`3ca21e1`](https://github.com/chh-ay/sheetwrite/commit/3ca21e185049ce810f17165aa7ee321d23655953) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel opens exported workbooks with these tables, which it refused before:
  
  - a table whose Total Row was changed, for example with another formula, or with other text in place of "Total";
  - a table with a line break in a header or in the text of its Total Row.
  
  Workbooks with a text of more than 255 characters in a Total Row can now be imported.

- [#2298](https://github.com/chh-ay/sheetwrite/pull/2298) [`4b27b1b`](https://github.com/chh-ay/sheetwrite/commit/4b27b1b5932528141f2365d90a3f1ae16cb43185) Thanks [@chh-ay](https://github.com/chh-ay)! - When an app has two copies of `@sheetwrite/core`, because `@sheetwrite/xlsx` came in another version, the XLSX export says so once in the console of a development build and names the command that shows both.

- [#2270](https://github.com/chh-ay/sheetwrite/pull/2270) [`7f3b1b8`](https://github.com/chh-ay/sheetwrite/commit/7f3b1b84981c23bda039ce2f43d13e35ec35792c) Thanks [@chh-ay](https://github.com/chh-ay)! - - A formula that nobody can read, such as `=ROW( ,1)`, no longer stops a workbook from being opened or saved as XLSX.
  - `=A1:.B2:C3#` no longer stops the saving either: XLSX export writes it as Excel spells it. In a chain of ranges, the `#` belongs to the last pair, so `=A1:B2:C3:D4#` is saved with the spill of `C3:D4`, not of `D4`.

- [#2430](https://github.com/chh-ay/sheetwrite/pull/2430) [`ac0cbe2`](https://github.com/chh-ay/sheetwrite/commit/ac0cbe2b92ad9a7d4a54cf0706283b739ab3eba6) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export marks more formulas as always calculated, as Excel does: also those that read only the filled cells of an array with changing results, such as `=A2*2` below `=RANDARRAY(3)` in `A1`.

- [#2263](https://github.com/chh-ay/sheetwrite/pull/2263) [`92773d2`](https://github.com/chh-ay/sheetwrite/commit/92773d278724a2f6e5b22f92517c41bfad53cab9) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine reads the cells and formulas of an `.xlsx` file. Some files read differently, mostly as Excel reads them:
  
  - The cells of a shared formula all use the text of its first cell.
  - Of two array formulas that need the same cells, the first one spills; the other cells keep the values saved in the file.
  - A file with a table that has the name of a defined name is refused. Before, the table was dropped.
  - Times and durations in a workbook with 1904 dates no longer move by four years.
  
  A refused file now names the part and the byte where reading stopped. The limits `maxXmlElements` and `maxXmlTextBytes` no longer count the cells of a worksheet; `maxCells` still does.

- [#2392](https://github.com/chh-ay/sheetwrite/pull/2392) [`fcc0ee0`](https://github.com/chh-ay/sheetwrite/commit/fcc0ee0f01d04ef3ad087bbfe3c251efdc93d56f) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel can open every workbook that is saved here, however many formats it has.
  
  - Excel refuses a file with more than 206 number formats of its own. Of a workbook with more, 206 are kept, and the other cells show their value in a similar format of Excel: a date stays a date, a percentage a percentage. A warning says how many number formats that concerns. Before, Excel couldn't open such a file.
  - A cell whose file gives it the second fill of the list shows gray dots, as in Excel; before, it had no fill.

- [#2261](https://github.com/chh-ay/sheetwrite/pull/2261) [`c7f70f1`](https://github.com/chh-ay/sheetwrite/commit/c7f70f1274e1a58b16a34f8f13a9937b9593320d) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbooks with a hidden column of width 0, which is how Excel often saves one, open again. They were refused with "column width is invalid". The column stays hidden and has the default width when you show it.

- [#2278](https://github.com/chh-ay/sheetwrite/pull/2278) [`e850ab4`](https://github.com/chh-ay/sheetwrite/commit/e850ab42f217648ed01037b05ff9a6d0741687f9) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening an `.xlsx` file that needs more memory than the engine has left is refused with a `resource-limit` error that says so. Open workbooks stay as they are, with their unsaved edits. Before, the open failed with an internal message, and later edits could fail too.

- [#2278](https://github.com/chh-ay/sheetwrite/pull/2278) [`e850ab4`](https://github.com/chh-ay/sheetwrite/commit/e850ab42f217648ed01037b05ff9a6d0741687f9) Thanks [@chh-ay](https://github.com/chh-ay)! - A pivot table whose source is no longer in the file no longer keeps the whole `.xlsx` file from opening. On a worksheet the pivot is left out, its cells keep their values, and `onWarning` names it. On a dashboard it shows `#REF!`.
  
  Deleting the table that a pivot with measures reads works again: the pivot shows `#REF!`, and undo brings it back.
  
  When the engine refuses a workbook, the error gives the engine's reason. Before, some errors blamed the cell limit instead.
- Updated dependencies: @sheetwrite/core@0.9.0

## 0.8.1

### Patch Changes

- [#2061](https://github.com/chh-ay/sheetwrite/pull/2061) [`33afa23`](https://github.com/chh-ay/sheetwrite/commit/33afa23c4b193d88499918cac9f5d49ebf7e4308) Thanks [@chh-ay](https://github.com/chh-ay)! - `EUROCONVERT` survives a round trip with Excel. An Excel file calls it through a link to the Euro Currency Tools add-in; import reads those calls as plain `EUROCONVERT` formulas, and export writes the add-in link back so Excel calculates them with the add-in loaded. `FILTERXML` no longer counts as a function that reads external data, so a formula that uses it on cell text stays live.

- [#2072](https://github.com/chh-ay/sheetwrite/pull/2072) [`abac0f5`](https://github.com/chh-ay/sheetwrite/commit/abac0f55c0508416c98e8bd3006d2ff2f1c203f7) Thanks [@chh-ay](https://github.com/chh-ay)! - Circular references work as in Excel while iterative calculation is off:
  
  - A formula that reads its own cell, directly or through other formulas, shows 0 instead of `#CYCLE!`, and so does every formula that reads it, also one entered later: with `A1` = `=A1+1`, `=LEN(A1)` shows 0. An edit that breaks the loop calculates them again. `#CYCLE!` is gone from the error values, and `REF_CYCLE` from `@sheetwrite/core`.
  - An XLSX file keeps the values Excel saved for a loop and the formulas that read it, as Excel shows them when it opens the file, until an edit reaches the loop. Turning iteration off also keeps the values a loop shows. The new `saved` field of a snapshot cell holds a formula's saved value.
  - `store.circularReferences()` lists each loop's cells. The grid's `circular-reference` event reports an edit that closes a new loop, and `grid.getCircularReference()` returns the cell the spreadsheet shell's status bar names, as in "Circular References: A1". The first edit that closes a loop opens a warning, once, as in Excel.
  - A pivot table whose output keeps changing its own source keeps its last output instead of showing `#CYCLE!`.

- [#2057](https://github.com/chh-ay/sheetwrite/pull/2057) [`32a018f`](https://github.com/chh-ay/sheetwrite/commit/32a018f27c0ab657783b45434b6f795394553385) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables with grouped dates open in Excel without a repair. A date field grouped into levels such as months and days was saved with each level linked to a finer one, which Excel repairs by dropping the pivot table; the levels are now linked from finer to coarser, as Excel writes them.

- [#2036](https://github.com/chh-ay/sheetwrite/pull/2036) [`fe5e540`](https://github.com/chh-ay/sheetwrite/commit/fe5e54009699ed412aacb605996000d5f7787897) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.

- [#2027](https://github.com/chh-ay/sheetwrite/pull/2027) [`15c54fb`](https://github.com/chh-ay/sheetwrite/commit/15c54fb6967db1fba720455f211e417a39162450) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening a workbook whose tables Excel fills from queries, such as Power Query, gives one warning that names every such table, instead of one warning per table. It says what happens: the tables' data is imported, the query links are kept so Excel can refresh them after export, and Sheetwrite does not refresh them.

- [#2080](https://github.com/chh-ay/sheetwrite/pull/2080) [`9c56236`](https://github.com/chh-ay/sheetwrite/commit/9c56236ce6fc1758f631f6e283691851e695adcd) Thanks [@chh-ay](https://github.com/chh-ay)! - Carriage returns (`\r`) in cell text survive a trip through Excel. On export they are written as `_x000D_`, as Excel writes them; before, Excel read `a\r\nb` and `a\rb` as `a\nb`. On import, a line break that Excel saved as a raw `\r\n` reads as `\n`, following XML's line-end rules; before, `a\nb` came back as `a\r\nb` and `a\r\nb` as `a\r\r\nb`.

- [`99500a1`](https://github.com/chh-ay/sheetwrite/commit/99500a1718bf696a468fe1b186a77b58cd67be31) Thanks [@chh-ay](https://github.com/chh-ay)! - Opening or saving a workbook without charts no longer downloads the XLSX codec's chart code, which is about 9 KB less (Brotli). A workbook with charts loads that code when it needs it.
- Updated dependencies: @sheetwrite/core@0.8.1

## 0.8.0

### Minor Changes

- [#1776](https://github.com/chh-ay/sheetwrite/pull/1776) [`7fb30d3`](https://github.com/chh-ay/sheetwrite/commit/7fb30d3d08f062ce3e375e81501d8dab753af014) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart axes get Excel's Format Axis › Labels › Label Position (`ChartAxis.labelPosition`: `low`, `high` or `none`; absent is Next to Axis). Low and High move an axis's labels to that end of the axis it crosses, so a bar or column chart with negative values can keep its category labels clear of the bars, and None hides the labels but keeps the axis line. XLSX reads and writes it as `c:tickLblPos`; before, a workbook that set Low, High or None drew its labels next to the axis.

- [#1792](https://github.com/chh-ay/sheetwrite/pull/1792) [`8e225eb`](https://github.com/chh-ay/sheetwrite/commit/8e225eb799a23c88eadf0c46ee122a2c3961192e) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's combo charts. In a column, line or area chart each series can take its own chart type (`ChartSeries.kind`: `column`, `line` or `area`, with its own `grouping`) and read a secondary value axis (`ChartSeries.secondaryAxis`). The series of one kind on one axis form one plot; plots draw areas behind columns behind lines, and the legend lists them in that order. The secondary vertical axis has its own scale and Format Axis options (`axes.y2`, `axes.y2Title`); deleting it puts its series on the primary axis, as in Excel, and `axes.x2` with `hidden: false` draws the secondary horizontal axis over the plot. Insert › Charts › Chart lists Excel's Insert › Combo Chart presets (Clustered Column - Line, Clustered Column - Line on Secondary Axis, Stacked Area - Clustered Column) and Custom Combination, each with its own icon; the chart panel sets each series's chart type and axis, and the Format pane formats the secondary axes. XLSX reads and writes them as Excel's plots on two pairs of axes, so an Excel combo chart imports and Excel opens Sheetwrite's combo charts as the same chart. `chartPlots`, `chartLegendOrder` and `isComboChart` are new in `@sheetwrite/core/codec`.

- [#1701](https://github.com/chh-ay/sheetwrite/pull/1701) [`2864bd3`](https://github.com/chh-ay/sheetwrite/commit/2864bd306cf8561549b501914aac13f8cf4e4713) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts take Excel's data table. Chart Elements › Data Table and Add Chart Element › Data Table (None, With Legend Keys, No Legend Keys) show the values in a table under the plot area of a column, bar, line or area chart, a column per category and a row per series, drawn as Excel draws it. Quick Layout 5 adds one with legend keys. The new `dataTable` field holds it, with its legend keys and its horizontal, vertical and outline borders, and XLSX writes and reads it as `c:dTable`.

- [#1547](https://github.com/chh-ay/sheetwrite/pull/1547) [`5121070`](https://github.com/chh-ay/sheetwrite/commit/51210706be93a88e57e1ccc6539d33dc40d90c4e) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts hold Excel's chart element formatting ([#1381](https://github.com/chh-ay/sheetwrite/issues/1381)). `ChartDefinition` gains `dataLabels` (Value, Category Name, Series Name, Percentage, Label Position and number format), `colors` (Chart Design › Change Colors: Colorful Palettes 2 to 4 and Monochromatic Palettes 1 to 13), `chartArea` and `plotArea` (Fill and Border), and `axes.x` and `axes.y` (Bounds Minimum and Maximum, Major unit, number format, and major and minor gridlines). Each `ChartSeries` gains `fill`, `line` (color, width in points and dash type), `marker` (Built-in type and size) and its own `dataLabels`. Colors are `#rrggbb` or a theme accent, `accent1` to `accent6`. Every field is optional, and an absent field keeps the automatic format, so existing documents draw as before.
  
  XLSX export writes them as DrawingML: `c:spPr`, `c:marker`, `c:dLbls`, axis `c:scaling`, `c:majorUnit`, `c:numFmt` and gridlines, and a Chart Colors part for the palette. The import reads them back, and keeps Excel's automatic colors automatic. The chart's style IDs round-trip as they are: `style`, the ID of its Office Chart Style part (Chart Design › Chart Styles), and `legacyStyle`, its `c:style`.
  
  An exported chart now has major gridlines on its value axis, as Sheetwrite draws it and as Excel's new charts do; before, Excel opened it without gridlines.

- [#1813](https://github.com/chh-ay/sheetwrite/pull/1813) [`55ed695`](https://github.com/chh-ay/sheetwrite/commit/55ed69516a1f3c23eb34b0ecef2ae6a3ca9ef2d3) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's radar charts. `ChartKind` gains `radar`: a spoke per category from the top, clockwise, a polygon gridline at each value tick, the value labels up the first spoke and each series as a closed line, as Excel draws Radar. A series with a marker draws it, as Radar with Markers does, and `ChartDefinition.radarFilled` fills each series instead, as Filled Radar does. The value axis ends at the first tick past the data, Categories in reverse order run anticlockwise, and a deleted axis keeps the web. Insert › Charts › Chart lists Radar, Radar with Markers and Filled Radar, each with its own icon, and puts a new radar's legend at the top; Chart Elements and the Format pane leave out the axis titles, data table and smoothed line a radar does not have. XLSX reads and writes `c:radarChart` with `c:radarStyle`; Excel opens the files without a repair and draws them as Sheetwrite does.

- [#1765](https://github.com/chh-ay/sheetwrite/pull/1765) [`43adc47`](https://github.com/chh-ay/sheetwrite/commit/43adc47fc47dbfd1e913459c32d576c22de7d605) Thanks [@chh-ay](https://github.com/chh-ay)! - Column, bar, line and area charts get Excel's Stacked and 100% Stacked types (`ChartDefinition.grouping`: `stacked` or `percentStacked`). Each series stacks on the ones before it: bars stack positive and negative values apart, lines and areas keep a running total, and 100% Stacked scales each category to 100% on an axis that ends at 100%. Stacked bars overlap fully at Excel's 150% gap width, their data labels sit in the middle of each bar, an area's labels sit in the middle of its band, and a stacked column, line or area chart's legend at the side lists the last series first, as Excel does. Insert › Charts › Chart and the chart panel's types list the eight new types, each with its own icon. XLSX reads and writes them as `c:grouping`, with Excel's gap width and overlap.
  
  Automatic value axes step as Excel's do: by 1, 2 or 5 times a power of ten (never 2.5), in at most 12 steps, with ticks at least 44 px apart across a bar chart's or a scatter chart's horizontal axis. A 100% stacked bar chart at Insert › Chart's size now steps by 20%, and a bar chart with a side legend by 2, as in Excel.

- [#1763](https://github.com/chh-ay/sheetwrite/pull/1763) [`73ff2b4`](https://github.com/chh-ay/sheetwrite/commit/73ff2b436977eb9facb73572b138eef8e4e00419) Thanks [@chh-ay](https://github.com/chh-ay)! - Data model: calculated columns, as Power Pivot's. A calculated column adds a DAX formula column to a model table, computed per row; measures read it and model pivots group by it. The store's `getCalculatedColumns`, `setCalculatedColumn` and `removeCalculatedColumn` and the Calculated Columns panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them. The field list no longer squeezes a pivot's own fields to nothing when related tables or measures fill its pane, and on a phone the first Field List press opens it. XLSX export writes them into Excel's data model with their values, Excel calculates the same values, and import reads them back from Excel's files.

- [#1755](https://github.com/chh-ay/sheetwrite/pull/1755) [`8bca268`](https://github.com/chh-ay/sheetwrite/commit/8bca26839151c22748e5e42995d09f003d141b63) Thanks [@chh-ay](https://github.com/chh-ay)! - Tables can be marked as date tables, as with Excel's Mark as Date Table: in the data model panel, pick a table's date column, or call `store.setDateTable({ table, column })` and `store.removeDateTable(table)`. A filter on a date table's date column, such as the dates `TOTALYTD` computes, replaces every other filter on that table, so a month on the rows no longer cuts a year to date down to that month. As in Excel, a table related to the facts by a column of dates acts as a date table without a mark, and a table related by another key, such as a whole-number `DateKey`, acts as one only when marked. The mark is undoable, synced and kept in version history. XLSX export writes it into Excel's data model, where Excel opens the table marked, and import reads Excel's marks.

- [#1775](https://github.com/chh-ay/sheetwrite/pull/1775) [`e5f7d53`](https://github.com/chh-ay/sheetwrite/commit/e5f7d53c669227b8d7cf599b056b6558069020b9) Thanks [@chh-ay](https://github.com/chh-ay)! - Data model: hierarchies, as Power Pivot's. A hierarchy orders some columns of a model table into levels, such as Year, Quarter and Month. The store's `getHierarchies`, `setHierarchy` and `removeHierarchy` and the Hierarchies panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them: ticking one puts its levels on Rows. XLSX export writes them into Excel's data model with their members, Excel's PivotTable Fields lists and drills them, and import reads them back from Excel's files.
  
  The Measures, Calculated Columns and Hierarchies panels list their entries as the Name Manager lists names: selecting a row edits it, and its Remove icon deletes it. A hierarchy's levels move with Move Up and Move Down icons, new glyphs on the icon sheet. A list row without a second line now centres its name on its buttons, and a row without a leading icon starts its text at the row's padding.

- [#1786](https://github.com/chh-ay/sheetwrite/pull/1786) [`dfbf888`](https://github.com/chh-ay/sheetwrite/commit/dfbf888eab29096efb2120c3ebb027b3db3d1aa6) Thanks [@chh-ay](https://github.com/chh-ay)! - Data model: a model table whose worksheet table a saved query fills is written as Excel writes a query loaded to a table and to the Data Model, when export has a Power Query codec. Excel's model loads the table through the query, with a data source whose connection string is encrypted with the model's key as Excel encrypts it, and the worksheet table is filled from the model. The model stores the table's values, so Excel shows them, and the pivots and measures over them, before a refresh, and Refresh runs the query. Relationships, measures, calculated columns and hierarchies on such a table work as on any model table, and a workbook with saved queries no longer keeps its data model in Sheetwrite metadata only. A file Sheetwrite wrote this way is written the same way again after a reopen.

- [#1755](https://github.com/chh-ay/sheetwrite/pull/1755) [`8bca268`](https://github.com/chh-ay/sheetwrite/commit/8bca26839151c22748e5e42995d09f003d141b63) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures can use DAX time intelligence over a table of dates: `TOTALYTD`, `TOTALQTD` and `TOTALMTD` (with a fiscal year end such as `"6/30"`), `DATESYTD`, `DATESQTD`, `DATESMTD`, `SAMEPERIODLASTYEAR`, `DATEADD`, and the `PREVIOUS` and `NEXT` month, quarter and year functions, so `=CALCULATE([Sales], SAMEPERIODLASTYEAR(Dates[Date]))` is last year's sales. Values by month, year and in total were checked against Excel's own data model, and XLSX export writes these measures into Excel's model, where Excel computes the same values.

- [#1749](https://github.com/chh-ay/sheetwrite/pull/1749) [`a0d83c1`](https://github.com/chh-ay/sheetwrite/commit/a0d83c11118e5aa0785e2e9bc6650a7363f4d712) Thanks [@chh-ay](https://github.com/chh-ay)! - Relationships of the data model can be inactive, as in Excel: `active: false` on a relationship, or the Active box in the Relationships panel. Two tables may then relate through several key pairs, with one active path between them. A measure turns an inactive relationship on with `USERELATIONSHIP` as a `CALCULATE` filter argument, so `=CALCULATE(SUM(Orders[Qty]), USERELATIONSHIP(Orders[ShipDay], Days[Day]))` is the quantity shipped on each day. Pivots group only through active relationships, and the values were checked against Excel's own data model.
  
  XLSX export writes an inactive relationship into Excel's data model as Excel does, so Excel lists it as inactive and computes `USERELATIONSHIP` measures with the same values, and import reads the inactive relationships of an Excel data model.

- [#1722](https://github.com/chh-ay/sheetwrite/pull/1722) [`3833e0f`](https://github.com/chh-ay/sheetwrite/commit/3833e0f6e4fa3b33dad956a3c8f36c4a6720576e) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes a workbook's data model as Excel's own, so Excel for Windows opens the file with its relationships in Manage Relationships and its measures in the data model, calculated by Excel. Export writes the `xl/model/item.data` part ([MS-XLDM]) with the tables that relationships, measures and model pivots use, a connection per model table, their hidden `_xlcn.` names and the `x15:dataModel` declaration. Measures are written as their DAX text. The writer is TypeScript and loads only for workbooks with a data model. When Excel could not load the model (a measure DAX cannot express, a key column with blanks or repeated values, a cell error, a name a file cannot hold, or other data connections), export keeps it in Sheetwrite metadata only, as before, and says why. Model pivots are still written as the cells of their current output. Import no longer reports the data model part as dropped. `@sheetwrite/core/codec` exports `numberFormatDateKind`.

- [#1860](https://github.com/chh-ay/sheetwrite/pull/1860) [`e28115c`](https://github.com/chh-ay/sheetwrite/commit/e28115c3bf31892af085f1dc7344f65de68e0d12) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTables that Excel made over its data model now import as live model pivots. Before, they stayed as Excel wrote them, and their output came in as plain values. Each field names a model column, either of a worksheet table or of a table only Excel's model holds. Each value is a model measure, or the summary behind an implicit measure such as `Sum of Amount`. Report filters and the manual filters of row and column fields become the items the pivot keeps. The pivot calculates in Sheetwrite, and export writes it back as a PivotTable over the model, which Excel opens and refreshes. A PivotTable that uses something that writing cannot carry stays as Excel wrote it, with a warning: calculated members, named sets, user hierarchies, slicers or timelines, subtotals, a layout other than compact, or formats.
  
  A model pivot is also written with more of Excel's filters than before: a report filter that keeps several items, and a manual filter of a row or column field. Its implicit Average, Min, Max and Count values carry the data field `subtotal` Excel writes for them.

- [#1735](https://github.com/chh-ay/sheetwrite/pull/1735) [`887d0e3`](https://github.com/chh-ay/sheetwrite/commit/887d0e3f3857b4f54538980071fc7a7df035d99b) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import reads the measures of an Excel data model from its model part, so a measure made in Excel's Power Pivot opens as a Sheetwrite measure when its DAX uses functions Sheetwrite's measures evaluate; other measures are reported. A measure Sheetwrite saved takes the formula Excel saved under its name. The model part is read only when the file has one.

- [#1730](https://github.com/chh-ay/sheetwrite/pull/1730) [`ba6267f`](https://github.com/chh-ay/sheetwrite/commit/ba6267f4b6a10b81106940993322e204a7df3960) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes a pivot over the data model as a PivotTable over Excel's data model, so Excel for Windows lays it out from the model when it opens the file and refreshes it. Its values are the model's measures and Excel's implicit measures (Sum, Count, Average, Min, Max of a column), and a report filter that keeps one item or all of them is a page field. The pivot's current output is written as cells until Excel lays it out. A model pivot with settings Excel's model pivot cannot carry this way is still written as cells, with a warning. Import reads such a PivotTable back as the Sheetwrite pivot it came from, and a workbook opened from an Excel file with a data model writes its model and model connections again.

- [#1904](https://github.com/chh-ay/sheetwrite/pull/1904) [`0752cf9`](https://github.com/chh-ay/sheetwrite/commit/0752cf98ceb6bf3cbd7e629a490d7975beaefb48) Thanks [@chh-ay](https://github.com/chh-ay)! - Plain `http://` links are kept, as Excel keeps them. `isSafeExternalHyperlink` admits an absolute `http:` URL under the rules of `https:`: a host, no user name or password, no control characters, at most 2,048 characters. XLSX import keeps an Excel file's `http://` links instead of dropping them with a `hyperlink` warning, and export writes them back. `setHyperlink`, synced operations, pasted links and the ribbon's **Link** form accept them, and following one opens it in a new tab with `noopener,noreferrer`, as an `https:` link does. Every other scheme, such as `javascript:`, `vbscript:`, `data:` and `file:`, is still refused.

- [#1797](https://github.com/chh-ay/sheetwrite/pull/1797) [`0ab295c`](https://github.com/chh-ay/sheetwrite/commit/0ab295c405b5926bbcbdaa0209d23e80df5b294b) Thanks [@chh-ay](https://github.com/chh-ay)! - An Excel workbook whose data model has a table that Power Query loads is saved with its model intact. A table loaded to a worksheet table and to the Data Model reads as that worksheet table, with its measures and relationships. A table loaded only into the Data Model ("Only Create Connection" and "Add to Data Model") keeps its data, measures, relationships and PivotTables in Excel's model, which a save writes back unchanged while the data model, the saved queries and the sheets of the model's tables are as opened. After a change there, the save writes Sheetwrite's model and reports each table only Excel's model held with the new warning code `model-loss`, whose `lost` field says what is lost. `grid.confirmXlsxExport(warnings)` asks the user before such a file is written, as Excel's compatibility checker does.

- [#1737](https://github.com/chh-ay/sheetwrite/pull/1737) [`ccea37e`](https://github.com/chh-ay/sheetwrite/commit/ccea37e7a4a9911a91909daf922f349fdb832557) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export spells a `GETPIVOTDATA` over a model pivot written as a PivotTable in Excel's model names (`"[Measures].[Total]"`, `"[Products].[Category].&[Fruit]"`), which Excel's model PivotTable takes instead of captions, and import spells it back in captions. A model pivot with one row field is written with the items of its output, so Excel's `GETPIVOTDATA` reads it as soon as the file opens.

- [#1850](https://github.com/chh-ay/sheetwrite/pull/1850) [`86961be`](https://github.com/chh-ay/sheetwrite/commit/86961be50df4f8cfc1c97348c9a26aea78285adf) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** Sheetwrite now states the oldest browsers and Node it runs on, and needs Chrome 140, Edge 140, Firefox 133, Safari 18.2 (on macOS and iOS) or Node 25, or later versions. Node 24 is no longer supported. On an older runtime `initSheetwrite()` rejects with a `SheetwriteError` whose `code` is the new `"unsupported-runtime"`, and whose message names these versions.
  
  These are the first versions with the `Uint8Array` base64 and hex methods, which now write, read and check all base64 and hex text. Workbooks that keep large parts of their source file, such as pictures or an Excel data model, open and save several times faster: with an 8 MB picture, opening takes about a sixth of the time and saving about a third. Committing a sort of a million rows is about 30 ms faster.
  
  Migration: move servers and scripts that load `@sheetwrite/*` packages to Node 26, the long-term support release. A host that still serves older browsers can catch `"unsupported-runtime"` and show its own message, or stay on 0.7. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/) and [Supported browsers](https://www.sheetwrite.dev/docs/start/installation/#supported-browsers).

- [#2021](https://github.com/chh-ay/sheetwrite/pull/2021) [`fec02c9`](https://github.com/chh-ay/sheetwrite/commit/fec02c9517860d770ba03d137de3f1dbd401cdb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.

- [#1931](https://github.com/chh-ay/sheetwrite/pull/1931) [`b49bf0e`](https://github.com/chh-ay/sheetwrite/commit/b49bf0e93db4220d607a7d6e1ca7576c634f98f2) Thanks [@chh-ay](https://github.com/chh-ay)! - Pictures open from and save to XLSX as Excel's own pictures. Import reads each picture with its placement (Move and size with cells, Move but don't size with cells, or Don't move or size with cells), name, alt text, decorative mark and locked aspect ratio, and checks every image part as untrusted: its format and size come from its own header, and anything other than a PNG, JPEG, GIF or SVG within the picture limits stays a kept part. A linked, cropped, turned or grouped picture stays a kept part too. Export writes each image once under `xl/media`; an SVG goes with the PNG rendition Excel shows, and a WebP, which Excel cannot draw, as that PNG alone. An inserted SVG or WebP now keeps its PNG rendition in `WorkbookMedia.fallback`.

- [#1462](https://github.com/chh-ay/sheetwrite/pull/1462) [`3d3ee23`](https://github.com/chh-ay/sheetwrite/commit/3d3ee2354baeb16bebdb2252e020e4d911f4f5cb) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivots draw in Excel's default PivotTable style, PivotStyleLight16, so a pivot stands out from plain cells: a light Accent 1 header row with a line under it, bold subtotal rows, a bold Grand Total row with the header fill and a line over it, a bold Grand Total column, and compact row labels indented one level per row field. The colours are tinted toward the grid's background, so they read in light and dark themes, and they draw under the cells' own formats. A dashboard's pivot view draws the same style. The new `PivotDefinition.style` (`PivotStyle`) holds the style name and Excel's PivotTable Style Options: `rowHeaders`, `columnHeaders`, `bandedRows` and `bandedColumns`. XLSX import keeps a pivot's `pivotTableStyleInfo` name and options, and export writes them. The new `CellStyle.indent` is Excel's Format Cells indent level (0 to 250); the grid paints it and XLSX keeps it as `<alignment indent>`.

- [#1559](https://github.com/chh-ay/sheetwrite/pull/1559) [`e323540`](https://github.com/chh-ay/sheetwrite/commit/e32354043c8865ec29848dd05c675d50a9148a8b) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivots expand and collapse their items as Excel's do: the +/- buttons before an outer item's label, a double-click on the label, and Expand/Collapse in the PivotTable menu (Expand, Collapse, Expand Entire Field, Collapse Entire Field, Collapse to and Expand to a field). `PivotDefinition.showExpandButtons: false` hides the buttons, and XLSX files keep it as `showDrill`. Typing over an item's label names the item, and over Row Labels, Column Labels or a field's caption renames it. Show Details, the PivotTable menu and Generate GetPivotData read every report layout. On a phone the field list opens only from Show Field List, so selecting a pivot cell leaves the sheet in view.

- [#1494](https://github.com/chh-ay/sheetwrite/pull/1494) [`f5374ed`](https://github.com/chh-ay/sheetwrite/commit/f5374ed13db805cb3a5e3a9ee876afd8783b833c) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables answer the mouse and the keyboard as Excel's do. Double-click a value for Show Details: a new sheet, left of the pivot's, lists the source rows behind it as a table, in one undo step; `enableShowDetails: false` on a pivot (Excel's Enable Show Details, XLSX `enableDrill`) turns it off. Double-click a field's or a value's caption for its settings; a double-click never opens the cell editor on a pivot. Right-click a pivot cell for Excel's PivotTable menu instead of the cell menu: Copy, Format Cells, Number Format, Refresh, Sort, Filter (Clear Filter From, Keep Only Selected Items, Hide Selected Items), Subtotal "Field", Move, Remove "Field", Summarize Values By, Show Details, Field Settings or Value Field Settings, and Show or Hide Field List; Insert, Delete and Clear Contents, which a pivot's output refuses, are not offered. Typing over a value field's caption renames it. While entering a formula, pointing at a pivot value inserts `GETPIVOTDATA(...)` for it, as Excel's Generate GetPivotData does; `GridConfig.generateGetPivotData: false` inserts the plain reference. Context menu rows can show a check mark with `ContextMenuItem.checked`.

- [#1579](https://github.com/chh-ay/sheetwrite/pull/1579) [`94394cb`](https://github.com/chh-ay/sheetwrite/commit/94394cb6d83111b203caa1c93590f3375d77f1c8) Thanks [@chh-ay](https://github.com/chh-ay)! - Typing the name of another item of the same field over a pivot item's label moves that item there, as in Excel, and the field keeps the order as `PivotFieldSettings.itemOrder` until a sort replaces it. XLSX files keep the order as Excel's manual item order, which import now reads instead of keeping such pivots as opaque parts. Expand, or a double-click, on an item of the innermost field opens Excel's Show Detail dialog, which adds the chosen field as the innermost field, shown under that item only.

- [#1553](https://github.com/chh-ay/sheetwrite/pull/1553) [`fceeeda`](https://github.com/chh-ay/sheetwrite/commit/fceeedaca6fe4f9d88eed3d39b790a3a5262e0d0) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import and export keep a pivot's grouped fields, every Show Values As calculation, calculated fields and sorts by value as a native PivotTable, so a file from Excel opens with the same pivot and saves back as one. Date groupings (years, quarters, months, days, runs of days, hours, minutes, seconds) and number ranges are written as Excel's `fieldGroup` with `rangePr` and its items; a grouping that names its source field is that field's own, as Excel's Group Field makes it. Group Selections are written with `discretePr`. Show Values As writes its base field and base item, (previous) and (next) included, and Excel 2010's calculations (% of Parent Row, Column or Total, % Running Total In and the ranks) as an `x14:dataField`, so those pivots no longer stay in Sheetwrite metadata. Calculated fields are cache fields with a `formula`, a sort by value an `autoSortScope` that names the value field and the item it sorts in, and each written cache carries the x14 `pivotCacheId` that slicer caches name. Pivots the reader could not map before for these reasons now import as definitions; a pivot whose grouped items Excel lists in a manual order still stays an opaque part.

- [#1823](https://github.com/chh-ay/sheetwrite/pull/1823) [`1ebc3f9`](https://github.com/chh-ay/sheetwrite/commit/1ebc3f92a2ef35836a861a387cbc262922f52301) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook whose Power Query queries load tables only into Excel's Data Model keeps those tables when you change its data model in Sheetwrite (add a measure, a relationship, a hierarchy or a calculated column). Export writes each one back into the model as Excel loads such a query: bound to the query's connection, with the rows Excel stored, in Excel's order. Excel then opens the file without a repair, lists the table, and Refresh runs the query again. Only a table that can't be written back that way still raises the `model-loss` warning that `grid.confirmXlsxExport` lists before the file is written: one loaded by a source other than Power Query, one whose rows can't be read, or one whose query is no longer in the workbook. Tables over 1,048,576 rows are written in segments of that size, as Excel cuts them.
  
  A calculated column now records the type of its values in the model, as Excel does. Before, Excel held the column as needing a recalculation, and a measure saved over it failed until the model was refreshed. A data model that Sheetwrite writes again after an edit to a saved query keeps its connections part linked to the workbook.

- [#1539](https://github.com/chh-ay/sheetwrite/pull/1539) [`f452b5c`](https://github.com/chh-ay/sheetwrite/commit/f452b5c93bdf9677d52bfde28efae6438bdb051f) Thanks [@chh-ay](https://github.com/chh-ay)! - Give each table its own AutoFilter, as Excel does: filter buttons on its header row with the AutoFilter dropdown, filters that hide only its data rows beside the worksheet AutoFilter, Table Design › Filter Button and Data › Filter, Clear and Reapply in a table, and the filters in XLSX in the table part's `autoFilter`. A table column's filter is `WorkbookTableColumn.filter`. `ColumnFilter`, `CustomColumnFilter`, `FilterCondition` and `DynamicDateFilter` are still exported from `@sheetwrite/core`.

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - Number, date, time and text-length validation conditions no longer take `min` and `max`; their bounds are a `comparison` only. Write `{ kind: "number", min: 1, max: 10 }` as `{ kind: "number", comparison: { operator: "between", min: 1, max: 10 } }`, a lone `min` as `comparison: { operator: "greaterThanOrEqual", value: min }` and a lone `max` as `comparison: { operator: "lessThanOrEqual", value: max }`. TypeScript points at each one, and a document or operation that still has `min` or `max` fails validation with `invalid-value` at `condition.min` or `condition.max`. A condition without a `comparison` takes any value of its kind. XLSX import now gives every rule its `comparison` with Excel's operator, so a rule Excel stores as "between" or "equal to" reads back as that operator.

- [#1504](https://github.com/chh-ay/sheetwrite/pull/1504) [`d8959a4`](https://github.com/chh-ay/sheetwrite/commit/d8959a45ebc6bba6fe0263ba6bd1280663546405) Thanks [@chh-ay](https://github.com/chh-ay)! - Keep the workbook default font, as Excel does. XLSX import reads the font of Excel's Normal cell style (for example Aptos Narrow 11 from Excel 365, Arial 10, or 等线 11 and 宋体 11 from Chinese-locale Excel and WPS) into the new snapshot field `workbook.defaultFont` (`WorkbookFont`: `fontFamily` and `fontSize` in CSS pixels), and export writes it back as the Normal font and for every cell font without its own family or size, instead of Calibri 11. The grid draws cells without their own font, the headers and the editor in it, with fallbacks of close metrics for browsers that lack the font, and `Theme.font` stays the font of workbooks without one. Column widths are converted with the default font's digit width, so columns of a CJK workbook keep their width in Excel, and the default row height follows the font. Snapshots, sync and version history keep the field. A workbook without a default font still exports in Calibri 11.

- [#1576](https://github.com/chh-ay/sheetwrite/pull/1576) [`1bdcd6e`](https://github.com/chh-ay/sheetwrite/commit/1bdcd6e8fd464976ca789c9654ceb3128ef93ca8) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's PivotTable slicers and timelines now import as live `Sheet.slicers` when every PivotTable they filter is imported. A save writes them back as Excel slicer and timeline parts with the slicer caches' selections. A pivot's Date Filters › Between (`PivotDefinition.dateFilters`) reads from and writes to Excel's `dateBetween` filter.

- [#2012](https://github.com/chh-ay/sheetwrite/pull/2012) [`36a1af0`](https://github.com/chh-ay/sheetwrite/commit/36a1af0cfd5a7a9a1a8d752b43e8ebcabe58a7ce) Thanks [@chh-ay](https://github.com/chh-ay)! - Reading back a workbook Sheetwrite wrote before 0.8.0 no longer clears the defaults that writer put in its charts: a legend it wrote on the right reads as `legend: "right"` and a line series it wrote without a marker reads with an automatic marker (`marker: {}`). Workbooks written by 0.8.0 read back as before. Set `legend` or `marker` yourself if you want the chart's defaults back.

- [#1546](https://github.com/chh-ay/sheetwrite/pull/1546) [`3576bfb`](https://github.com/chh-ay/sheetwrite/commit/3576bfb5fd83cfabd6bdc47a65ed6d1b5885d218) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX files keep Excel's formatting and sheet views that import used to drop with a warning, and export writes them back as Excel wrote them:
  
  - **Underlines.** `CellStyle.underline` takes Excel's Double, Single Accounting and Double Accounting underlines as `"double"`, `"singleAccounting"` and `"doubleAccounting"`; `true` stays Single.
  - **Diagonal borders.** `CellBorders.diagonal` is Excel's diagonal line, with `up` and `down` for the corners it runs between.
  - **Pattern and gradient fills.** `CellStyle.patternStyle` and `patternColor` are Excel's 17 pattern styles in their pattern color over `backgroundColor`, and `CellStyle.gradientFill` is Excel's Fill Effects gradient, linear or path. Fill Color and No Fill replace a pattern or a gradient, as in Excel.
  - **Sheet views.** `Sheet.zoom`, `Sheet.rightToLeft` and `Sheet.split` keep each sheet's zoom, Sheet Right-to-Left and split panes. They are view state, saved with the sheet as `activeCell` is.
  - **Print areas and titles.** `_xlnm.Print_Area` and `_xlnm.Print_Titles` import as the sheet-scoped names `Print_Area` and `Print_Titles`, as Excel's Name Manager lists them, and export as Excel's names again.
  
  Snapshots and the document protocol carry the new fields, so a host can read and set them.

- [#1822](https://github.com/chh-ay/sheetwrite/pull/1822) [`88f8391`](https://github.com/chh-ay/sheetwrite/commit/88f83916400ec7e32640d54bdde165a1b5d81024) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import reads the tables that only Excel's data model holds, such as a Power Query query loaded only to the Data Model, as read-only stored tables (`DataModel.storedTables`), with the measures and relationships Excel's model keeps on them. The add-on's `modelStore` part reads their rows from Excel's column store in a worker of its own, in a chunk loaded only for such a workbook, and on the main thread one column at a time where no worker can start. A model table whose column store can't be read gives an import warning.

### Patch Changes

- [#1496](https://github.com/chh-ay/sheetwrite/pull/1496) [`c05462b`](https://github.com/chh-ay/sheetwrite/commit/c05462bd06cfa16b0b22b01eec316d717eb71477) Thanks [@chh-ay](https://github.com/chh-ay)! - A grid opens with an active cell, as Excel does, so commands that need a selection, such as Data Validation, work before the first click. Each sheet opens on the cell it was saved with, else on its top-left cell, and opening the grid does not take the page's focus. The saved cell is `Sheet.activeCell`: XLSX import reads Excel's `<selection activeCell>` from the sheet view's active pane, and `grid.exportSnapshot()` and an XLSX export of the grid write each sheet's current active cell. It is view state: moving the selection is no document change, so it makes no undo step and no collaborator sees it.
  
  Frozen rows and columns stay in the grid's accessibility tree however far the other cells scroll, as they stay on screen.

- [#1912](https://github.com/chh-ay/sheetwrite/pull/1912) [`ae34461`](https://github.com/chh-ay/sheetwrite/commit/ae3446159ef81e5d09237c76c99ff1b2d77517bb) Thanks [@chh-ay](https://github.com/chh-ay)! - Host functions can be async, as Excel's custom functions can. A function that returns a promise shows `#BUSY!` until it settles, then its result, and the formulas that read it recalculate. Formulas that call it with the same arguments share one call and its result. With `cancelable: true` the function receives a call object first, whose `signal` aborts once no cell waits for the result: the cell was edited, cleared or recalculated with other arguments, or the grid was destroyed. A rejected promise shows `#VALUE!`. `whenFormulasCalculated(store)` from `@sheetwrite/core/functions` resolves once every call has settled. An XLSX export writes a `#BUSY!` formula without a saved result.
  
  A host function can return an error, such as `{ kind: "error", error: "#N/A" }`, which the formula shows; it showed `#VALUE!`.
  
  `getCellLoadState` reports a cell of a dense datasource sheet as `"unloaded"` while the grid shows it loading, as on a paged sheet; it reported `"loaded-empty"`.

- [#1715](https://github.com/chh-ay/sheetwrite/pull/1715) [`155715f`](https://github.com/chh-ay/sheetwrite/commit/155715fa7449462467e16db7b8f8b226aa2d1d8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts made in Excel show their automatic titles. Excel saves a chart title or an axis title nobody typed without text and draws "Chart Title", the series name on a pie or a chart with one series, or "Axis Title"; XLSX import used to drop those titles. A chart with one series that Excel left without a title element but with `c:autoTitleDeleted val="0"` shows its series name, as in Excel. The chart title draws at Excel's 14 pt, regular weight.

- [#1732](https://github.com/chh-ay/sheetwrite/pull/1732) [`5258fcb`](https://github.com/chh-ay/sheetwrite/commit/5258fcbb98a9a0e8368aed62ba291c2bbaf0b04c) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart axes draw as Excel's do. An automatic value axis leaves 5% of the data's span past each end before rounding to its major unit (a maximum of 8 gets an axis to 9, as in Excel), ticks sit as close as Excel's, the category axis line is light grey, and category labels sit next to the zero line when values go negative. Area charts fill opaquely and put their points on the tick marks, edge to edge; Axis position › On tick marks (`ChartAxis.onTickMarks`) sets it on line and area charts. Dates on the category axis make a date axis that places each point by its date, a slot per day, month or year, as Excel's Automatic axis does; Axis Type (`ChartAxis.type`) picks Text axis or Date axis.
  
  Chart Elements › Axes and Quick Layouts 2, 8 and 11 delete axes (`ChartAxis.hidden`), Format Data Series › Series Options sets Gap Width and Series Overlap (`gapWidth`, `overlap`), and line charts get Excel's Quick Layout 12. XLSX writes and reads them as `c:delete`, the value axis's `c:crossBetween`, `c:gapWidth` and `c:overlap` (a bar chart without them draws at Excel's 150 and 0) and `c:dateAx` with `c:auto`.

- [#1716](https://github.com/chh-ay/sheetwrite/pull/1716) [`849ff21`](https://github.com/chh-ay/sheetwrite/commit/849ff21b91b81bda3a20e433c9d968ee7a51cf82) Thanks [@chh-ay](https://github.com/chh-ay)! - Bar charts put the first category next to the origin, at the bottom, and draw each category's first series lowest, as Excel does; their legend and data table already listed the series bottom up. Format Axis › Categories in reverse order (`ChartAxis.reverse` on the category axis) runs the categories from the far end, moving the value axis to the top of a bar chart or the right of a column, line or area chart, with the bars, legend and data table following. XLSX writes and reads it as the category axis's `c:orientation val="maxMin"`, with the value axis's `c:axPos` at the far end, as Excel saves it.

- [#1708](https://github.com/chh-ay/sheetwrite/pull/1708) [`21a8ce8`](https://github.com/chh-ay/sheetwrite/commit/21a8ce895f3ac77a90eaae1fd43de2eb57723c8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel draws an exported chart as Sheetwrite draws it. XLSX export used to leave out elements whose absence Excel reads its own way, so Excel smoothed line and scatter series, gave them automatic markers and a 3 pt line, drew a line through scatter points, drew negative bars without their fill, rounded the chart's corners and put a legend without a position on the right. The writer now writes each series's `c:smooth`, its marker (`c:symbol val="none"` on a line series without markers), its line width, no line on a scatter series without one, `c:invertIfNegative`, `c:roundedCorners`, the bar layout and the legend position Sheetwrite draws.
  
  Column and bar charts lay their bars out as Excel's default does, at a gap width of 219% and a series overlap of -27%, and a scatter series without a marker draws Excel's automatic 5 pt circle. On import, a line or scatter series without `c:marker` gets automatic markers, as Excel draws it.

- [#1713](https://github.com/chh-ay/sheetwrite/pull/1713) [`9ee9115`](https://github.com/chh-ay/sheetwrite/commit/9ee91153c0c7ff7b41200a3235599f4836580d3e) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart legends look and behave like Excel's. Each entry's key follows its series: a line, with the series's marker, for a line series; the marker for a scatter series; a 7 px square for columns, bars, areas and slices. Entries use Excel's 9 pt text and spacing, and a top or bottom legend that does not fit on one row wraps into centred columns of equal width. A bar chart lists its series bottom up, as its bars stack.
  
  The legend gains Excel's Top Right position (`legend: "topRight"`), Format Legend › Show the legend without overlapping the chart (`legendOverlay`), and deleted entries (`deletedLegendEntries`), all in the new Format Legend pane and in XLSX as `c:legendPos val="tr"`, `c:overlay` and `c:legendEntry`. An XLSX export of a store caches each chart series's name, categories and values, as Excel's save does; Excel applies a deleted legend entry only with the cache.

- [#1724](https://github.com/chh-ay/sheetwrite/pull/1724) [`b3e516c`](https://github.com/chh-ay/sheetwrite/commit/b3e516ca7713df95f0cfc36c0971050a5afa3d2f) Thanks [@chh-ay](https://github.com/chh-ay)! - Line and scatter series draw with Excel's defaults and offer Excel's line and marker options. A line without a width is 2.25 pt, with round caps and joins, and markers get Excel's 0.75 pt border in the series color. Format Data Series › Line adds Compound type (Simple, Double, Thick Thin, Thin Thick, Triple), Cap type, Join type and Smoothed line (`ChartLine.compound`, `cap`, `join`, `ChartSeries.smooth`); smoothed lines run in the curves Excel draws. Marker Options offers Automatic, None or Built-in with its Type and Size, and the marker gets its own Fill and Border (`ChartMarker.fill`, `line`). The Dash marker draws as Excel's short bar. XLSX writes and reads them as `a:ln`'s `cap`, `cmpd` and join element, `c:smooth` and the marker's `c:spPr`, and a line or scatter series without `c:smooth` imports smoothed, as Excel draws it.

- [#1815](https://github.com/chh-ay/sheetwrite/pull/1815) [`c09d346`](https://github.com/chh-ay/sheetwrite/commit/c09d34640c2971a8f7be00fc6c802fe5ac3d8910) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart series can hold its own points instead of reading cells, as Excel's Select Data takes an array constant such as `={1,2,3}`: `ChartSeries.values` and `categories` take a `ChartLiteral`, an array of numbers, text and `null` gaps. XLSX import reads an Excel chart whose series holds literal values or labels (`c:numLit`, `c:strLit`), which it used to drop, and export writes them back as literals.

- [#1748](https://github.com/chh-ay/sheetwrite/pull/1748) [`f167d68`](https://github.com/chh-ay/sheetwrite/commit/f167d68d63224af27f31132c15a58cc79ef3ddda) Thanks [@chh-ay](https://github.com/chh-ay)! - Pie and doughnut charts draw as Excel's do. A pie shows no automatic percentage labels; only data labels put text on its slices. Pies and doughnuts leave Excel's margin inside the plot area, so they draw at Excel's size, and their slices have Excel's 1.5 pt border in the background color, which the XLSX export writes in each `c:dPt` (`CHART_AUTOMATIC_SLICE_BORDER_POINTS`). A doughnut draws a ring per series, the first innermost, around Excel's 75% hole. Format Data Series › Series Options › Doughnut Hole Size (`ChartDefinition.holeSize`, 1 to 90%) sets the hole, and XLSX reads and writes it as `c:holeSize`.

- [#1741](https://github.com/chh-ay/sheetwrite/pull/1741) [`e98fd79`](https://github.com/chh-ay/sheetwrite/commit/e98fd79085ffe76578c6e284c3c8b2aaf312d942) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart text, borders and colors are Excel's. Labels, the legend and data labels are 9 pt grey (`--sheetwrite-color-text-secondary`, [#595959](https://github.com/chh-ay/sheetwrite/issues/595959) on white), the title 14 pt and axis titles 10 pt, and data labels have no outline. The chart area has a thin grey border unless its format sets another. `ChartDefinition.text`, `titleText` and `legendText`, `ChartAxis.text` and `ChartDataLabels.text` (`ChartText`: size in points, color, bold, italic) set the fonts, as Home › Font does on a selected chart element; the Format pane has a Font section for the chart area, the new Chart Title element, the axes, the legend and the data labels.
  
  Automatic series colors follow the workbook theme's accents, then Excel's darker and lighter variations of them past the sixth series. XLSX import keeps the theme part's colors in `WorkbookSnapshot.workbook.themeColors` (`WorkbookThemeColors`); a workbook without them draws Excel's default Office theme, `--sheetwrite-chart-default-1` to `-6`. Hosts recolor charts with `--sheetwrite-chart-1` to `-6`, which the stylesheet no longer declares. Export writes each chart's text as `c:txPr`, the grey gridlines, axis lines and chart area border, and a theme part for `themeColors` when no theme part was kept, so Excel draws the chart as Sheetwrite does.

- [#1569](https://github.com/chh-ay/sheetwrite/pull/1569) [`35b2f1e`](https://github.com/chh-ay/sheetwrite/commit/35b2f1ec4db49d635dd1fe5defc1d25e7e3c6bc3) Thanks [@chh-ay](https://github.com/chh-ay)! - A conditional format can cover several areas, as Excel's Applies to lists them: `ConditionalFormatRule.ranges` holds the areas after `range`. The rule's formulas are written for its first area's top-left cell, and top, average, duplicate and unique rules, colour scales, data bars and icon sets read all its areas together. XLSX import keeps a `sqref` with several areas as one rule and export writes the same `sqref`, where import used to split it into one rule per area. Inserting and deleting rows and columns, cutting and pasting move each area, and pasting over part of a rule keeps the rest of its areas as one rule.

- [#1485](https://github.com/chh-ay/sheetwrite/pull/1485) [`2aafa3a`](https://github.com/chh-ay/sheetwrite/commit/2aafa3ac3783b9bae872cc4e4bd347ada8ecec66) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional formats cover Excel's rule types. New predicates: `compare` (Excel's Cell Value rule with all eight operators, and numbers or formulas such as `=$B$1` as operands), `text` (does not contain, begins with, ends with), `noBlanks`, `errors`, `noErrors`, `date` (A Date Occurring), `top` (Top/Bottom N or N %), `average` (above or below, or by standard deviations), `duplicates` and `unique`. Colour scales, data bars and icon sets are drawn in the cell as Excel draws them: a two- or three-colour scale fills the cell, a data bar grows from the left or from an axis for negative numbers, and an icon from any of Excel's 20 icon sets sits at the cell's left, with custom icons and Show Value off. Top, average, duplicate and scale rules read their whole range, not only the cells on screen. A sheet holds up to 65,536 rules where it held 32 (`MAX_CONDITIONAL_FORMAT_RULES`).
  
  XLSX import reads every one of these rule types, joined to their Excel 2010 (x14) extensions, where it dropped them with a `format-loss` warning before, and export writes them back, with the x14 extension for data bars and for x14 or custom icon sets. A `cellIs` rule with `between`, `notBetween`, `notEqual`, `>=` or `<=`, or with a reference or formula as its operand, imports as `compare`.

- [#1570](https://github.com/chh-ay/sheetwrite/pull/1570) [`817ce20`](https://github.com/chh-ay/sheetwrite/commit/817ce207c625098dc0b1c994cfea2965f3fc613c) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional-format formulas convert between the file's spelling and the editor's, as cell formulas do: import reads `_xlfn.XOR(…)` as `=XOR(…)`, and export writes the `_xlfn.` prefix back, so Excel reads the function. Relative references stay written for the top-left cell of the rule's first area.

- [#1821](https://github.com/chh-ay/sheetwrite/pull/1821) [`e41cb89`](https://github.com/chh-ay/sheetwrite/commit/e41cb895a7f405777f52cde855a0f9c2743b354a) Thanks [@chh-ay](https://github.com/chh-ay)! - File > Open loads a large workbook faster. The XLSX reader validates the snapshot it builds, and the store that loaded it then validated every cell a second time. The grid's own File > Open now hands the store the reader's check, so the store repeats only the limits of its own options. A snapshot your code passes to `createGridFromSnapshot`, `grid.importWorkbook` or `SheetwriteStore.fromSnapshot` is validated in full, as before, and so is one read with `fromXlsxWorkbook`.

- [#1687](https://github.com/chh-ay/sheetwrite/pull/1687) [`5b452fb`](https://github.com/chh-ay/sheetwrite/commit/5b452fbe082b325bfb3a4a24b016a01e13fc103b) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine refuses the formulas Excel refuses at entry, as typed entry already did: a call of a built-in function with too few or too many arguments, an incomplete pair (`=COUNTIFS(A1:A9)`), or a value where a reference must be (`=COUNTIF(1,1)`, `=ROW({1})`). Such a formula behaves as one that does not parse: an API call or snapshot keeps it and its cell shows `#VALUE!`. XLSX import drops it and keeps the cell's saved value, and XLSX export writes the cell's value instead, each with the new `formula-loss` warning, as Excel removes such a formula from a workbook it opens. The rules come from the formula contract inventory, read by the engine's build and by formula help; `FormulaArgumentMetadata` gains `paired` and `refusesValues`. The inventory now matches Excel 16.0's entry rules for `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `IF`, `TEXTSPLIT`, `PROB`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, `SORTBY`, `AGGREGATE` and `COUNTBLANK`.

- [#1572](https://github.com/chh-ay/sheetwrite/pull/1572) [`e80c7d7`](https://github.com/chh-ay/sheetwrite/commit/e80c7d7d5cb495dd973745f12b9cab7c93fabe06) Thanks [@chh-ay](https://github.com/chh-ay)! - Errors that Sheetwrite writes now carry a stable `messageId`, such as `"addon-listed-twice"`, that names the exact failure; `SheetwriteError.toJSON()` includes it. The new errors reference in the docs lists every id with its English text. `code` and the English `message` are unchanged.

- [#1532](https://github.com/chh-ay/sheetwrite/pull/1532) [`9a9dd99`](https://github.com/chh-ay/sheetwrite/commit/9a9dd99431858163eaae68aeeb5f4e9c9a8edcf8) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's full alignment options. `CellStyle.align` adds Fill (`"fill"`, the text repeats across the cell), Justify (`"justify"`), Center Across Selection (`"centerAcrossSelection"`, centered over the empty cells to its right that share it, without a merge) and Distributed (`"distributed"`); `verticalAlign` adds `"justify"` and `"distributed"`; `indent` now also moves distributed text in from both edges. New `CellStyle.shrinkToFit` draws text wider than its cell in a smaller font, and `CellStyle.textRotation` turns text by an angle from -90 to 90 degrees or stacks its letters (`"vertical"`). The grid paints each of them, row and column auto-fit make room for turned text, and XLSX import and export keep them as `<alignment horizontal vertical indent shrinkToFit textRotation>`.
  
  Format Cells › Alignment has Excel's layout: the full Horizontal and Vertical lists, Indent, Wrap text and Shrink to fit, and Orientation with Vertical Text, a dial and Degrees. Home › Alignment adds Decrease Indent, Increase Indent and the Orientation menu (Angle Counterclockwise, Angle Clockwise, Vertical Text, Rotate Text Up, Rotate Text Down, Format Cell Alignment), each with its own glyph. New `grid.actions.stepIndent(direction)` and `grid.actions.setTextRotation(rotation)`, and `grid.actions.formatCells({ tab })` opens the dialog on a tab.

- [#1707](https://github.com/chh-ay/sheetwrite/pull/1707) [`2d794ba`](https://github.com/chh-ay/sheetwrite/commit/2d794baf0a1536da7cb7f37c3f3ee7607acd4777) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import reads the relationships of an Excel data model whose tables Excel added to the model through hidden `_xlcn.` names, as Excel 365 does, and no longer reports those names as dropped. When Excel saved a Sheetwrite file, the relationships made in Excel join the ones in Sheetwrite's metadata, instead of being ignored, and a saved relationship that Excel deleted between two of its model tables is gone.

- [#1688](https://github.com/chh-ay/sheetwrite/pull/1688) [`b1d894f`](https://github.com/chh-ay/sheetwrite/commit/b1d894f6718c9b7660edc7c4d9931fd2d784dc29) Thanks [@chh-ay](https://github.com/chh-ay)! - **Visible change: a loading value is now `#GETTING_DATA`, Excel's name for it, in place of `#LOADING!`.** A formula whose engine family or datasource cells have not loaded yet has the value `#GETTING_DATA`: `getCell` returns it, `ERROR.TYPE` gives 8 for it, and the grid still paints the loading bar where its text would be. Code that compared a value with `"#LOADING!"` compares it with `"#GETTING_DATA"` now.
  
  Typing `#SPILL!`, `#CALC!` or `#GETTING_DATA` into a cell, in any letter case, stores that error value, as Excel does: `ERROR.TYPE` gives 9, 14 and 8, and `CellErrorCode` names all three. A typed `#GETTING_DATA` shows its text, not the loading bar, and a screen reader reads it as written. A formula may contain `#GETTING_DATA`, while Excel refuses `=#SPILL!` and `=#CALC!` when they are entered, and so does the grid.
  
  An error value too wide for its cell shows a run of `#`, as a number does and as Excel shows `#########` for `#GETTING_DATA` at the default column width. An error value no longer spills over empty cells beside it.

- [#1473](https://github.com/chh-ay/sheetwrite/pull/1473) [`9d53505`](https://github.com/chh-ay/sheetwrite/commit/9d53505171b059fae71bc18d20f3e192e1e50434) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas accept Excel's implicit intersection operator `@`, which was a syntax error before: `=@A1:A10` returns the cell in the formula's row, and `=@SEQUENCE(3)` returns the top-left value, as in Excel. XLSX import reads a formula that the file does not mark as a dynamic array the way Excel does, with implicit intersection: `=A1:A10` imports as `=@A1:A10` and returns one value instead of spilling, `=SUM(A1:A3*B1:B3)` as `=SUM(@A1:A3*@B1:B3)`, and Excel's `_xlfn.SINGLE(A1:A10)` reads as `@A1:A10` instead of `#NAME?`. A workbook that an earlier Sheetwrite saved with such a formula opens with `@` where Excel shows it. A legacy array formula (Ctrl+Shift+Enter) imports as a formula that spills from its first cell instead of inert text, and a data table keeps the values Excel saved, its first cell's included. Export writes a formula that reads a range as an array where Excel would intersect it, such as `=SUM(A1:A3*B1:B3)`, as a dynamic array, so Excel computes the same result; it leaves out an `@` that Excel shows anyway and writes any other as `_xlfn.SINGLE`. Export also writes `AVG` and `POW` as `AVERAGE` and `POWER`, which Excel showed as `#NAME?`. `formulasFromXlsx` takes a `legacy` flag for formulas without dynamic-array metadata, `convertXlsxFormulas` takes the same flag after `exporting`, and `XlsxFormulaEngine.convert` takes the direction `"import-legacy"`.

- [#1453](https://github.com/chh-ay/sheetwrite/pull/1453) [`63cad14`](https://github.com/chh-ay/sheetwrite/commit/63cad14c69725ae9893e9d356e21766ce3cbe37b) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook with Excel slicers or timelines imports and opens again. Excel writes a defined name that holds `#N/A` for each slicer and timeline, such as `Slicer_Region`, and the engine refused it, so the whole workbook failed to load with `invalid named range`. Formulas and defined names now accept error constants such as `#N/A` and `#DIV/0!`, and the `Sheet1!#REF!` that Excel writes for a reference whose cells were deleted, as Excel does: `=#N/A` returns `#N/A` where it returned `#VALUE!` before, and a formula that uses such a name returns the error. XLSX import drops a defined name that a store would still refuse, such as `=Sheet1!Name`, with an `unsupported-feature` warning whose new `name` field names it and whose message gives the reason, and imports the rest of the workbook. `SheetwriteStore.fromSnapshot` still refuses a snapshot with such a name.

- [#1480](https://github.com/chh-ay/sheetwrite/pull/1480) [`f584722`](https://github.com/chh-ay/sheetwrite/commit/f584722218e2b86c6180cc2b3424981ebd60bdd1) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel slicers, timelines and query tables survive a Sheetwrite round trip, so Excel opens them working again. XLSX import keeps each slicer and timeline cache, slicers and timelines part and drawing shape as kept parts where it dropped them before, and export lists them again in the `extLst` of `workbook.xml` and of their sheet, with the table, column and sheet numbers of the saved file. A slicer or timeline is kept while the table column it lists, or each kept PivotTable it filters, is kept; otherwise it is dropped with an `unsupported-feature` warning that names it, and its shape leaves the drawing. A slicer over a PivotTable that Sheetwrite reads as a pivot definition is still dropped, because export writes that PivotTable anew. Sheetwrite does not show Excel slicers or apply their filters.
  
  A table that a data connection fills keeps its `queryTable` part: export writes the table as a query table again, with its fields renumbered to the table's columns, so Excel can refresh it from the kept connections. Before, only a Power Query codec wrote a query table. `XlsxSourceGraph` has a new `links` field: the tables, columns and sheets that a kept part names by Excel's numbers.

- [#1747](https://github.com/chh-ay/sheetwrite/pull/1747) [`7a32b82`](https://github.com/chh-ay/sheetwrite/commit/7a32b822ad90f287b9f1b50407fed76e0b9ddbb4) Thanks [@chh-ay](https://github.com/chh-ay)! - A data model whose table has a column named `ID`, `Key`, `Unique_Name`, `Member_Name`, `Member_Caption`, `Member_Value` or `Member_Unique_Name` now refreshes in Excel. Export names such a column's attribute relationship with a trailing `_`, as Excel does and as it already did for `Name`; before, Excel refused to refresh the model ("'ID' is one of the reserved words").

- [#1812](https://github.com/chh-ay/sheetwrite/pull/1812) [`acefab0`](https://github.com/chh-ay/sheetwrite/commit/acefab0ce364c3ae63679034d9cbb0e703ee1b95) Thanks [@chh-ay](https://github.com/chh-ay)! - The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.

- [#1518](https://github.com/chh-ay/sheetwrite/pull/1518) [`6f4918c`](https://github.com/chh-ay/sheetwrite/commit/6f4918c2ec185a6016cc35ad020ac28f9100bbb9) Thanks [@chh-ay](https://github.com/chh-ay)! - Add Excel's PivotTable Analyze and Design tabs, which show while the active cell is in a pivot. Analyze has PivotTable Name and Options, Field Settings, Refresh and Refresh All, Change Data Source, Clear All and Clear Filters, Select (Labels and Values, Values, Labels, Entire PivotTable), Move PivotTable, PivotChart, Recommended PivotTables and Field List. Design has Subtotals, Grand Totals, Report Layout (compact and tabular form), the PivotTable Style Options and the PivotTable Styles gallery. Add Excel's Value Field Settings (Custom Name, which refuses a source field's name as Excel does, Summarize Values By and Number Format through Format Cells), PivotTable Options, Change PivotTable Data Source, Move PivotTable and Recommended PivotTables (also on Insert › Tables). Data › Refresh All also refreshes pivots. New `PivotDefinition` options `autofitColumns` (Excel's "Autofit column widths on update", on by default) and `preserveFormatting` ("Preserve cell formatting on update"), kept in XLSX as `useAutoFormatting` and `preserveFormatting`. The Recommended PivotTables preview is styled by the new stylesheet part `styles/pivot-dialogs.css`.

- [#1557](https://github.com/chh-ay/sheetwrite/pull/1557) [`9941822`](https://github.com/chh-ay/sheetwrite/commit/9941822b5cbee74862f3d043a474d3bdfe95f91d) Thanks [@chh-ay](https://github.com/chh-ay)! - The XLSX writer can list the items of more source fields in a pivot cache, which the slicers connected to a pivot will name.

- [#1718](https://github.com/chh-ay/sheetwrite/pull/1718) [`2c274b1`](https://github.com/chh-ay/sheetwrite/commit/2c274b146501d8be55fdc84b9973e1fc2771d10a) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTables group, sort, name and share caches as Excel does.
  
  - A number grouping's last range takes its end: 0 to 8 by 2 makes `0-1`, `2-3`, `4-5`, `6-8` and `>8`. Over values that are not all whole, a range ends where the next starts (`0-2`, `2-4`).
  - A sort by value in an item of a grouped field, such as the year 2027, now sorts by that item when the sort comes from an Excel file. A saved date or number grouping keeps its items in place in Excel, so the sort reads the item it names.
  - Every saved value field has a name, its caption by default ("Sum of Units", "Sum of Units2"), so Excel heads its values. A Count Numbers field is captioned "Count of Units", as in Excel.
  - PivotTables of one source with the same groupings and calculated fields are saved on one pivot cache, so a slicer connected to all of them filters all of them in Excel.

- [#1837](https://github.com/chh-ay/sheetwrite/pull/1837) [`ffd6e1e`](https://github.com/chh-ay/sheetwrite/commit/ffd6e1e4c3fe6e3516b29c2c9661e948381a5e85) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTable grand totals read and write as Excel means them. Excel writes its Grand Totals "On for Rows Only" (the Grand Total column at the right, no Grand Total row) as `rowGrandTotals="0"`, and "On for Columns Only" (the Grand Total row at the bottom, no Grand Total column) as `colGrandTotals="0"`. XLSX import and export had the two attributes the other way round, so a pivot from Excel with one of those choices showed the other one in Sheetwrite, and its output could show `#SPILL!` where the swapped total row ran past the sheet. A pivot's `rowTotals` and `columnTotals` keep their meaning; the docs of both now name the attribute Excel writes.
  
  An XLSX file written by an earlier Sheetwrite has the two attributes swapped for a pivot that showed only one of its grand totals, so such a file now opens with the other one, as Excel opens it.

- [#1654](https://github.com/chh-ay/sheetwrite/pull/1654) [`b887121`](https://github.com/chh-ay/sheetwrite/commit/b887121d99dea46cda7dc8f276b86c4e8095ddca) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel opens an exported PivotTable that groups dates or number ranges without a repair. The pivot cache now lists the items of every field a grouping groups, and writes a date grouping's field as dates, as Excel's own save does. Before, Excel stopped with "The PivotTable report was saved without the underlying data" and removed those PivotTables, because the cache holds no records and the grouped field listed none of its values.

- [#1471](https://github.com/chh-ay/sheetwrite/pull/1471) [`8bcdd0b`](https://github.com/chh-ay/sheetwrite/commit/8bcdd0b464544a7adfa3100823d0cc1e72cee906) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables show Excel's header and its field dropdowns. The header reads as Excel's does: the value field's caption ("Sum of Revenue") in the corner, "Column Labels" above the column items, "Row Labels" above the row items (each field's name in a tabular pivot), and "Grand Total" for the totals. Those header cells have filter buttons, which a click or Alt+Down opens: the AutoFilter dropdown with Select field, Sort A to Z and Z to A, Clear Filter, Label Filters (Date Filters on a date field), Value Filters with Top 10, and the item list with Search. Each choice changes the pivot's definition in one undo step, and a filtered field's button shows the filter glyph. Pivot definitions gain `labelFilters` and `valueFilters`, which the engine applies; value filters rank items among their siblings and leave filtered items out of the totals, as Excel does. XLSX files read and write them as native pivot filters. A value field named like a source field is refused with Excel's "PivotTable field name already exists."

- [#1448](https://github.com/chh-ay/sheetwrite/pull/1448) [`e8b4303`](https://github.com/chh-ay/sheetwrite/commit/e8b430313b95459e59d74d4fd46abb8cfa117e14) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot row and column labels show their source field's number format, as Excel does: a date field in Rows lists dates instead of serial numbers such as 45662, and currency or percent labels keep their format. A field's format is its first data cell's, else its column's. Compact layout shows every row field in one label column, so the engine's new `pivotRowDepths` export tells which field each output row belongs to. The labels take their format on the grid, in a dashboard's pivot view, in a PivotChart's categories and series names, and in the cells an XLSX export writes for a pivot's output. A native pivot in an exported XLSX file records each field's format on its cache field, as Excel does. Value cells keep their value field's format.

- [#1653](https://github.com/chh-ay/sheetwrite/pull/1653) [`feffa1e`](https://github.com/chh-ay/sheetwrite/commit/feffa1ea454b75c09e7626bfb3dca5f55afe03d9) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX export no longer makes Excel repair a worksheet where a pivot that stays in Sheetwrite metadata, such as a model pivot, writes its values as cells over formatted empty cells. The export wrote each such cell twice, once with its format and once with the pivot's value, and Excel's repair removed the second record ("Removed Records: Cell information"), so the pivot showed labels without values. Each cell is now written once: the pivot's value with the cell's format, under the value field's number format when it has one, as the grid shows it.

- [#1573](https://github.com/chh-ay/sheetwrite/pull/1573) [`0d7c834`](https://github.com/chh-ay/sheetwrite/commit/0d7c83462148f1f6786f7bb2124208a7da1863c5) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import and export keep a pivot's Repeat All Item Labels (Excel 2010's `fillDownLabelsDefault`) and a field's own Repeat item labels (`fillDownLabels`). Blank Rows is written on the row fields only and reads back as the pivot's setting, and a pivot's Field Settings read back in axis order.

- [#1542](https://github.com/chh-ay/sheetwrite/pull/1542) [`2c3d30f`](https://github.com/chh-ay/sheetwrite/commit/2c3d30f933b428b1847fe984fccdb76ea428ddc0) Thanks [@chh-ay](https://github.com/chh-ay)! - A Show Values As share now shows as a percentage everywhere the pivot's values appear. A value field shown as % of Column Total, for example, reads 8.00% instead of 0.08:
  
  - on a PivotChart's value axis, as Excel's linked-to-source axis shows it;
  - in a dashboard's pivot view;
  - in the cells an XLSX export writes for a dashboard pivot or a pivot kept in metadata.
  
  A native XLSX pivot now writes % of Row Total, % of Column Total, % of Grand Total and Index as the data field's `showDataAs`, and a share without its own format as the built-in `0.00%` format, as Excel writes them; import reads them back. A pivot that uses another Show Values As calculation stays in Sheetwrite metadata, with a warning, instead of a native pivot that would show plain sums.

- [#1637](https://github.com/chh-ay/sheetwrite/pull/1637) [`54f9070`](https://github.com/chh-ay/sheetwrite/commit/54f90706087276a55d996ab6ab84535a87987647) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook an earlier Sheetwrite saved with a query loaded to a table now opens in Excel without a repair after Sheetwrite saves it again. Its kept Power Query part said nothing about the table the query fills; the export now adds those fill details to that part's metadata, the same ones it writes for a new query, and keeps the rest of the part as it was.

- [#1786](https://github.com/chh-ay/sheetwrite/pull/1786) [`dfbf888`](https://github.com/chh-ay/sheetwrite/commit/dfbf888eab29096efb2120c3ebb027b3db3d1aa6) Thanks [@chh-ay](https://github.com/chh-ay)! - Saved queries in an exported XLSX file are listed in Excel's Queries & Connections. Before, Excel refreshed the query and its output table but did not list the query, so it could not be edited or reloaded from that pane: the Power Query permissions written with it carried an empty workbook group, which Excel does not accept. They are now written as Excel writes them.

- [#1628](https://github.com/chh-ay/sheetwrite/pull/1628) [`5d04c7e`](https://github.com/chh-ay/sheetwrite/commit/5d04c7e1976bc2616e3dd8f8c4beb9cbfbdeccbe) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook whose saved query loads to a table opens in Excel without a repair. Excel removed such a table ("Removed Feature: Table from /xl/tables/table1.xml part") because the export lacked what Excel writes for a Power Query table: the hidden `ExternalData_N` name of its range, an AutoFilter, each column's `uniqueName`, and the query's fill details in the Power Query metadata (that it loads to that table, with its columns and row count). The export now writes them as Excel does, and an import no longer keeps the hidden range names as defined names, so a re-export writes each once.

- [#1459](https://github.com/chh-ay/sheetwrite/pull/1459) [`f2fb98b`](https://github.com/chh-ay/sheetwrite/commit/f2fb98b742cb78ef8c6c8270b4aaf96e9e996ae6) Thanks [@chh-ay](https://github.com/chh-ay)! - A note shown with Show/Hide Note is saved with the workbook, as in Excel. `CellNote.visible` holds it, and the `setNote` operation's `visible` sets it as one undoable change. Editing a note's text keeps it shown or hidden. XLSX export writes a shown note as Excel does, with `<x:Visible/>` in its VML shape, and import reads it, so a note shown in Excel shows in the grid. Show All Notes stays a display setting for the session.
  
  On a phone, the ribbon's More tabs menu no longer closes as it opens when the page is scrolled to the ribbon: its popups are fixed before they are attached, so the browser's scroll anchoring no longer scrolls the page under them.

- [#1521](https://github.com/chh-ay/sheetwrite/pull/1521) [`1be9275`](https://github.com/chh-ay/sheetwrite/commit/1be9275f4216cea42f9dd847d5ceda39ec7e1fd4) Thanks [@chh-ay](https://github.com/chh-ay)! - A defined name can refer to a union of areas, as in Excel: `Sheet1!$A$1,Sheet1!$B$2:$B$3`, written without parentheses as Name Manager and XLSX files hold it. The functions that read a union read every area of the name (`SUM`, `COUNT`, `LARGE` and the others), `INDEX` picks an area with `area_num`, `AREAS` counts them, and the name in a value position is `#VALUE!`. XLSX import keeps such a name, where it used to drop it with an `unsupported-feature` warning, and export writes it back as Excel wrote it.

- [#1466](https://github.com/chh-ay/sheetwrite/pull/1466) [`10e8364`](https://github.com/chh-ay/sheetwrite/commit/10e8364f2c146c48c471e8daadfea1237f7cfcf6) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX file exported from a grid or store carries each formula's current value, as Excel writes it: numbers as they are, text with `t="str"`, booleans with `t="b"` and errors with `t="e"`. Protected View, file previews and readers that don't calculate, such as openpyxl with `data_only=True`, showed those cells empty before. A circular reference, which Sheetwrite shows as `#CYCLE!`, is written as 0 with no error, as Excel shows it, and a value still loading is left for Excel to calculate. Excel still recalculates the whole file when it opens it.
  
  Sheets can be as tall as Excel's, 1,048,576 rows: `DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet` was 1,000,000, so a store refused an Excel sheet filled to its last row. A formula can read 4,194,304 range cells, four whole columns at that height, where it gave `#NUM!` past 1,000,000; `=SUM(A:A)` on a sheet of 1,048,576 rows returned `#NUM!` before. XLSX import and export accept 4,194,304 cells by default (`maxCells` was 1,000,000), with 256 MiB per ZIP entry and 512 MiB in total (64 and 256 MiB before), and a snapshot can hold 512 MiB of JSON (64 MiB before), so such a workbook also loads in a store. `maxXmlElements` now counts the elements held at once: a worksheet's rows are released as they are read, so a sheet of more than about 700,000 cells no longer fails on it. Importing 4,194,304 numbers and loading them in a store peaks at about 1.6 GB of memory.

- [#1686](https://github.com/chh-ay/sheetwrite/pull/1686) [`6a347ef`](https://github.com/chh-ay/sheetwrite/commit/6a347ef96478d990177c30db762647f6be2c9c08) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export marks the formulas that Excel calculates every time it calculates as Excel saves them, `ca="1"`, with `aca="1"` too on a dynamic array: volatile formulas (`NOW`, `TODAY`, `RAND`, `RANDBETWEEN`, `OFFSET`, `INDIRECT`, `CELL` and `INFO`, nested too), circular references, blocked spills, and every formula that reads one of them. The engine finds them in one walk of the dependency graph.

- [#1677](https://github.com/chh-ay/sheetwrite/pull/1677) [`7303be8`](https://github.com/chh-ay/sheetwrite/commit/7303be8b6f5e7bea17bd46194c3a29d267f8b75a) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts whose categories have levels now open in Excel with every level of labels:
  - The category axis writes `c:noMultiLvlLbl val="0"`, as Excel does. Without it, Excel draws one row of labels.
  - A dashboard chart over a pivot that no pivot item writes now gets its points written as cells under the chart, laid out as a tabular pivot writes them, and its categories read those cells. Before, the categories were a `#REF!` reference, and Excel dropped their cached labels.

- [#1998](https://github.com/chh-ay/sheetwrite/pull/1998) [`de37602`](https://github.com/chh-ay/sheetwrite/commit/de37602e44b1df0f61ac08d4b358ad07cdfd751d) Thanks [@chh-ay](https://github.com/chh-ay)! - The XLSX package no longer loads the whole grid package, so converting files on a server starts faster.

- [#1828](https://github.com/chh-ay/sheetwrite/pull/1828) [`c5d66ff`](https://github.com/chh-ay/sheetwrite/commit/c5d66ff81f5b219b5fac48526ec9142f12475d05) Thanks [@chh-ay](https://github.com/chh-ay)! - A kept PivotTable that an XLSX export drops after an edit, such as Excel's own PivotTable over its data model, is now reported with `lost`, so `grid.confirmXlsxExport(warnings)` asks before the file is written. Its last values stay as cells.

- [#1531](https://github.com/chh-ay/sheetwrite/pull/1531) [`33263d8`](https://github.com/chh-ay/sheetwrite/commit/33263d8ad952db9f4dc43028e9cb3656be5a20eb) Thanks [@chh-ay](https://github.com/chh-ay)! - An Excel error cell, such as a cached `#N/A`, imports as an error value, as Excel reads it, when it holds one of the seven error constants: formulas see an error, and the import no longer warns. Any other error code still imports as text, with its warning. A typed error value exports as an Excel error cell, and table import and export carry its code as text.

- [#1617](https://github.com/chh-ay/sheetwrite/pull/1617) [`94f3f2c`](https://github.com/chh-ay/sheetwrite/commit/94f3f2c9a8facbc335e1966e2275d224308bb0eb) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export reads each formula once: the new engine export `exportXlsxFormulas` and its helper `formulasForXlsxExport(engine, formulas)` return the XLSX spelling and the dynamic-array formulas together, and core's `XlsxFormulaEngine` has the matching `exportFormulas(formulas)`. Export no longer calls `convertXlsxFormulas` and `xlsxArrayFormulas` on the same formulas.

- [#1467](https://github.com/chh-ay/sheetwrite/pull/1467) [`dd7175a`](https://github.com/chh-ay/sheetwrite/commit/dd7175ad4c0a77fe1d3d061efc61b36d347d68ee) Thanks [@chh-ay](https://github.com/chh-ay)! - Open a workbook whose frozen panes reach past its data, such as an empty sheet with its top two rows frozen, instead of refusing it. When a sheet has a view for more than one workbook window, the view of Excel's first window is the one read.

- [#1685](https://github.com/chh-ay/sheetwrite/pull/1685) [`070cc77`](https://github.com/chh-ay/sheetwrite/commit/070cc77ce9b44f2f759402a5198d664580c64962) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes `#SPILL!`, `#CALC!` and `#GETTING_DATA` as Excel 365 saves them, so Excel opens the file without repairing it. A typed or calculated `#SPILL!` or `#CALC!` is written as `#VALUE!` with a rich value that holds the error, and for a formula, why it shows it: the size a blocked spill would cover and whether a merge, a table or the sheet's edge blocks it, why a `#CALC!` has no result, or that the error came from another cell. A typed `#GETTING_DATA` is written as `#N/A`. An error that a spill shows in the cells it covers is written as an error, not as text. The `xl/metadata.xml` part is built for each file, with dynamic arrays first and rich values second, as Excel writes it. Import reads Excel's rich `#SPILL!` and `#CALC!` back as those errors.

- [#1660](https://github.com/chh-ay/sheetwrite/pull/1660) [`5a8d12e`](https://github.com/chh-ay/sheetwrite/commit/5a8d12ee757f6f5e226f6712fdd71e2f2a0226ca) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX export now records a PivotTable's real location: the range of the report body written as its cells, and where its first header row, first data row and first data column are. Before, Excel saw a one-cell PivotTable with cells written beside it. The export also sets Excel 2010's option that leaves out the row of the Values field's own label, which matches how Sheetwrite lays out the output. It also records the pivot as created and updated in the current Excel version, as Excel saves a pivot it builds. Before, Excel opened the pivot as an Excel 2007 PivotTable and silently dropped its slicers and timelines. Each worksheet pivot's export now carries the output's `headerRows` and `labelCols`.

- [#1609](https://github.com/chh-ay/sheetwrite/pull/1609) [`a882a04`](https://github.com/chh-ay/sheetwrite/commit/a882a04f052c907aaf73b6f73f4ff3954caa991e) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes text cells through a shared string table, as Excel does, so each distinct text is written once. Files are smaller and export and import faster; the cell values are the same.

- [#1607](https://github.com/chh-ay/sheetwrite/pull/1607) [`95fd2ab`](https://github.com/chh-ay/sheetwrite/commit/95fd2abc4b12faecfa7d2ccb00d6499b08b6c9c6) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import reads worksheet rows straight from the worksheet text, without building an element for each row and cell. The bench corpus imports about 13% faster and a 50,000-row file about 18% faster; resource limits, error messages and the imported snapshot are unchanged.

- [#1684](https://github.com/chh-ay/sheetwrite/pull/1684) [`6ccf059`](https://github.com/chh-ay/sheetwrite/commit/6ccf0599855e14500f0ee83d8cc3fc788add741e) Thanks [@chh-ay](https://github.com/chh-ay)! - A slicer or timeline cache is now named as Excel names it: after its source field, not after the slicer (`Slicer_Region`, then `Slicer_Region1`), with names already taken by kept caches skipped. A slicer imported from Excel therefore keeps its cache name when the workbook is saved again.

- [#1669](https://github.com/chh-ay/sheetwrite/pull/1669) [`93aa3ac`](https://github.com/chh-ay/sheetwrite/commit/93aa3ac9ae4cd762dc6a97bad911855e36fc99d6) Thanks [@chh-ay](https://github.com/chh-ay)! - Importing a workbook from Excel whose PivotTable slicer or timeline sits below or to the right of the sheet's last cell no longer fails with "Slicers must sit on a worksheet…". This often happens beside a pivot, because the pivot's rendered cells are read as its saved output. The sheet now grows to hold each slicer's anchor cell, as it already does for charts. Import also no longer warns that it dropped slicers and timelines it read as live ones.
  
  Saving such a workbook again no longer needs a repair in Excel:
  - The workbook and its sheets list kept table slicers and newly written PivotTable slicers together, PivotTable slicers first, as Excel requires.
  - New slicer and timeline parts avoid the names of kept parts.

- [#1810](https://github.com/chh-ay/sheetwrite/pull/1810) [`f55a7be`](https://github.com/chh-ay/sheetwrite/commit/f55a7be79c3dfe90a824f6f166b86fb60b295583) Thanks [@chh-ay](https://github.com/chh-ay)! - Saving a grid or a store as XLSX validates the workbook faster. Core builds that snapshot itself from the store, every part a fresh copy, so the XLSX writer now checks it with direct reads, as the reader checks the workbook it built, instead of proving each field of each cell a plain data property. The size limit, the type checks and the errors are the same, and a snapshot your code passes to `toXlsxWorkbook` still gets the full check. On a workbook of a million cells (100,000 rows by 10 columns, 200,000 formulas), a save from a store took 1,686 ms instead of 2,224 ms in Bun and 2,044 ms instead of 2,200 ms in Node (medians of 7); in Chromium the difference was within the noise of the run.

- [#1659](https://github.com/chh-ay/sheetwrite/pull/1659) [`8cb20ba`](https://github.com/chh-ay/sheetwrite/commit/8cb20bae20f1e161ec19da164e91e285374a33a8) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export no longer gives every `text` column Excel's Text format `@`. In Excel that format turns everything typed into the column into text, formulas too, so typing `=SUM(A1:A3)` into an empty cell of an exported sheet stayed text. A column now gets `@` only when its number format is `@`; a `text` column is General in Excel, and Sheetwrite's metadata in the file keeps its type.

- [#1648](https://github.com/chh-ay/sheetwrite/pull/1648) [`295fa5f`](https://github.com/chh-ay/sheetwrite/commit/295fa5fac493e09f63fbd3863ab1ae1335289a67) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook that Excel saved with a data validation below its last row of data opens again. Excel does not keep a sheet's saved dimension in step with its validations, so the sheet now grows to hold each rule, as it does for conditional formats and hyperlinks. A rule that runs past the sheet limits stops at the last row or column.
- Updated dependencies: @sheetwrite/core@0.8.0

## 0.7.4

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.4

## 0.7.3

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.3

## 0.7.2

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.2

## 0.7.1

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.1

## 0.7.0

### Minor Changes

- [#466](https://github.com/chh-ay/sheetwrite/pull/466) [`2800304`](https://github.com/chh-ay/sheetwrite/commit/28003040e4c0eed510d19bf960f65021bb522239) Thanks [@chh-ay](https://github.com/chh-ay)! - **Breaking:** add-ons install through one entry point, `initSheetwrite({ engine, source, addons })`.
  
  - Core exports one `SheetwriteAddon` type: a `name`, an optional `setup(context)` hook that gives core the add-on's page-wide parts, and an optional `grid({ grid, settings })` hook that runs for each new grid and may return a cleanup that runs when that grid is destroyed.
  - `initSheetwrite` takes one options object. `engine` selects the engine (the default engine otherwise), `source` gives explicit WASM bytes or a URL, and `addons` lists add-ons. Setup runs once per add-on, in list order, after the engine loads. A name listed twice in one call rejects with `invalid-argument` before any setup runs. A name installed by an earlier call is kept, so repeated calls, as framework adapters make, change nothing. The registry code loads only when a page installs an add-on.
  - `createGrid(host, { addons: { [name]: settings } })` and `createGridFromSnapshot` pass per-grid settings to an installed add-on. Settings for a name that `initSheetwrite` did not install reject with `invalid-argument` before the grid is built. A grid hook that throws destroys the grid.
  - Each add-on package exports one factory named `<name>Addon`, and each loads its heavy code on first use:
    - `chartsAddon()` from `@sheetwrite/charts`: the SVG drawing code loads when a grid is created.
    - `xlsxAddon()` from `@sheetwrite/xlsx`: the codec loads on the first XLSX call.
    - `functionsAddon([{ metadata, implementation }])` from `@sheetwrite/core/functions`: functions given at init apply to every grid; `addons: { functions: [...] }` adds functions to one grid and replaces init functions of the same name there. Functions register when a grid is created; there is no runtime add or remove.
    - `queriesAddon({ fetchSource })` from `@sheetwrite/queries`: each grid with a `fetchSource` gets a query session, which `querySessionOf(grid)` resolves to. The engine loads in the background when such a grid is created.
    - `historyAddon()` from `@sheetwrite/core/history`: a grid with `addons: { history: { archive, authorId } }` shows Version History and Save Version.
    - `externalLinksAddon({ resolve })` from `@sheetwrite/core/external-links`: gives each grid's Edit Links panel its Update Values resolver.
  - The React, Vue and Svelte grid components take an `addons` prop with the same per-grid settings. A change to it recreates the grid, like the other options that apply at creation.
  
  Removed: the `@sheetwrite/charts/register` entry; use `initSheetwrite({ addons: [chartsAddon()] })` instead.
  Removed: `registerChartsBackend()` from `@sheetwrite/charts`; use `initSheetwrite({ addons: [chartsAddon()] })` instead.
  Removed: the `@sheetwrite/xlsx/register` entry; use `initSheetwrite({ addons: [xlsxAddon()] })` instead.
  Removed: `registerXlsxBackends()` from `@sheetwrite/xlsx`; use `initSheetwrite({ addons: [xlsxAddon()] })` instead.
  Removed: `setChartRendererFactory` and `setChartViewProviderFactory` from `@sheetwrite/core`; use an add-on whose `setup` calls `context.charts({ views, renderer })` instead.
  Removed: `setXlsxWorkbookBackend`, `setXlsxTableImportBackend` and `setXlsxTableExportBackend` from `@sheetwrite/core`; use an add-on whose `setup` calls `context.xlsx({ workbook, tableImport, tableExport })` instead.
  Removed: the positional arguments of `initSheetwrite(source, engine)`; use `initSheetwrite({ source, engine })` instead.
  Removed: `registerFunction` from `@sheetwrite/core/functions`; use `functionsAddon([...])` at init or `createGrid(host, { addons: { functions: [...] } })` instead.
  Removed: `unregisterFunction` from `@sheetwrite/core/functions`; use a grid created without the function instead.
  Removed: `createQuerySession` from `@sheetwrite/queries`; use `queriesAddon({ fetchSource })` and `querySessionOf(grid)` instead.
  Removed: `registerQueryCommands` from `@sheetwrite/core`; use an add-on whose `grid` hook calls `context.queryCommands(commands)` instead.
  Removed: `createHistoryCommands` from `@sheetwrite/core/history` and `GridConfig.history`; use `historyAddon()` and `createGrid(host, { addons: { history: { archive, authorId } } })` instead.
  Removed: `HistoryCommandsOptions` from `@sheetwrite/core/history`; use `HistoryAddonOptions` instead.
  Removed: `connectExternalLinks` from `@sheetwrite/core/external-links`; use `externalLinksAddon({ resolve })` instead.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter treats a date column as Excel does. A number whose cell has a date format is a date, and a column of mostly dates offers Date Filters. The value list groups dates by year, month and day, and each value shows as its cell shows it (`$39.50`, not `39.5`). Before, only the column's own type and format counted.
  
  Date Filters adds Excel's periods: Tomorrow, Today, Yesterday, the next, this and last week, month, quarter and year, Year to Date, and All Dates in the Period. They are the new `ColumnFilter` kind `{ kind: "dynamic", type }`, typed `DynamicDateFilter`, with Excel's XLSX `dynamicFilter` names; `isDynamicDateFilter(name)` checks a name. XLSX import and export keep them, and export names a value list's numbers by their cells' text.

- [#736](https://github.com/chh-ay/sheetwrite/pull/736) [`2c06012`](https://github.com/chh-ay/sheetwrite/commit/2c0601238ee6b574f66bb10fab3e8a6515a2002b) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's AutoFilter, in the document model. `Grid.setAutoFilter(range)` turns filter buttons on for a range whose first row is the header, and `setAutoFilter(null)` turns them off; with an AutoFilter, column filters hide only the range's rows below the header, so the header, and rows above and below the range, always show. `getAutoFilter()` reads it and `reapplyFilter()` filters again after edits, as Excel's Reapply. The sheet's `autoFilter` saves with the snapshot, syncs to collaborators, follows inserted and deleted rows and columns, and is one undo step.
  
  A new column filter, `{ kind: "custom", join, conditions }`, holds Excel's custom AutoFilter: one or two conditions (equals, does not equal, greater or less than, begins with, ends with, contains, does not contain), joined by AND or OR. They match as COUNTIF criteria do, wildcards and blanks included.
  
  Column filters now keep through inserted and deleted rows, and move with their columns when columns are inserted, deleted or moved; before, any row or column edit cleared them.
  
  XLSX import reads a worksheet `<autoFilter>`, with value lists, custom filters and non-blank filters, instead of dropping it with a warning; rows the filter hid in Excel become filtered rows, not hidden ones. Export writes `<autoFilter>`, the `_xlnm._FilterDatabase` name and, when it comes from a grid or store, the rows the filter hides, so Excel opens the file filtered.

- [#503](https://github.com/chh-ay/sheetwrite/pull/503) [`55bffb1`](https://github.com/chh-ay/sheetwrite/commit/55bffb17ed553f16f652aaed03f2cbd87b27970d) Thanks [@chh-ay](https://github.com/chh-ay)! - Charts draw multi-level category labels, as Excel does ([#501](https://github.com/chh-ay/sheetwrite/issues/501)).
  
  - A category range of several rows and several columns holds one category level per column (per row when the values run along a row). The last column labels each point. `ChartSeriesView.categoryLevels` holds the outer levels, outermost first, each with `labels` and `formats`; a blank cell continues the group above it. `categories` stays the innermost level, so charts with one level do not change.
  - A chart over a pivot with more than one row field gets its outer row fields as outer levels. `categories` holds the leaf items, not the joined `East / Retail` label.
  - The renderer draws one row of labels per level: each outer label once, centered under its group, with lines between categories and groups. Crowded inner labels turn to read upward, and outer labels wrap. In bar charts the outer labels stand left of the inner labels and read upward.
  - `ChartDefinition.axes.multiLevelLabels: false` draws one row of labels, each the text of its levels from the outside in (Excel's Format Axis › Multi-level Category Labels, cleared). The Chart panel has a **Multi-level category labels** check box when the categories have levels.
  - XLSX writes category levels as `c:multiLvlStrRef` and reads them back; `c:noMultiLvlLbl` round trips. A chart over a pivot now reads the cells that hold the pivot's values, with the values as its cache: over a native worksheet PivotTable it is that table's PivotChart (`c:pivotSource`), and over a dashboard pivot item it reads the item's cells. Without such cells it keeps literal data; category levels then have the formula `#REF!` and the labels in their cache.

- [#480](https://github.com/chh-ay/sheetwrite/pull/480) [`8298eda`](https://github.com/chh-ay/sheetwrite/commit/8298edad91dc51947941284785a83a2a662cecb1) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes dashboards ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). Excel has no dashboard sheet, so each dashboard becomes a worksheet of its current values: pivot results, slicer selections and KPI values from the top-left of each item's box, and PivotCharts as native charts with literal data. The dashboard is saved in the Sheetwrite metadata and opens as a dashboard again. Core passes the computed values to the backend in the export context (`DashboardExport`, `DashboardItemExport`).

- [#408](https://github.com/chh-ay/sheetwrite/pull/408) [`03a98d7`](https://github.com/chh-ay/sheetwrite/commit/03a98d7ea5119b5b030a77bb69678e2dc63491f3) Thanks [@chh-ay](https://github.com/chh-ay)! - Keep the data model in XLSX files ([#229](https://github.com/chh-ay/sheetwrite/issues/229)). Relationships between workbook tables now round-trip through Sheetwrite metadata, with pivots over related tables. Import also reads the active relationships of an Excel data model (`x15:dataModel`) whose model tables load worksheet tables, matched through their workbook connections by table and column name; each other relationship is reported with a warning. Sheetwrite does not write an Excel data model, so Excel opens an exported file without one.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Data › Data Validation opens Excel's Data Validation dialog for the selection, with Settings, Input Message and Error Alert tabs, Clear All, and "Apply these changes to all other cells with the same settings". OK applies the rule to the selected cells as one undoable step; a larger rule keeps its other cells. When the selection holds several kinds of rule, or cells with and without one, Excel's question comes first. The command is also `grid.actions.dataValidation()`.
  
  `DataValidationCondition` gains Excel's other Allow choices: `{ kind: "any" }`, `{ kind: "time" }`, `{ kind: "custom", formula }`, and a list whose items come from a range or a defined name, `{ kind: "list", source: "=$H$2:$H$5" }` or `"=Regions"`; the list shows the cells' current values. Comparison bounds may be formulas, such as `"=TODAY()"`. `DataValidationRule.inCellDropdown: false` hides a list's arrow and list, as Excel's "In-cell dropdown" does. Formulas are relative to the rule's top-left cell and follow inserted and deleted rows and columns. A list compares text without case, and a text length rule measures numbers too, as in Excel.
  
  XLSX import and export keep every Data Validation type, formula sources and bounds, and the dropdown flag. Before, formula-based rules and the time, custom and any-value types were dropped.
  
  The engine's `previewFormulaWith` evaluates a formula as if a cell held a given value, without changing the store; a custom rule checks a typed value with it before the value is stored.

- [#343](https://github.com/chh-ay/sheetwrite/pull/343) [`1f2c4b0`](https://github.com/chh-ay/sheetwrite/commit/1f2c4b004364b864901c70303a661146c8e45911) Thanks [@chh-ay](https://github.com/chh-ay)! - Add defined-name formulas and a lazy Name Manager under Formulas › Defined Names in the ribbon, compact ribbon, and toolbar. Names can hold constants, calculated values, references, or a reusable LAMBDA. Saves and deletes use document transactions, undo/redo, and collaboration.
  
  Plain named formulas evaluate in both engines. Named LAMBDA calls require the full engine; the default engine keeps and round-trips definitions but returns `#NAME?` when called. Recursive calls stop at 64 nested calls with `#NUM!`, below Excel's parameter-dependent allowance.
  
  A concurrent structural edit and a named-formula edit conflict and force a document reload. The pending edit remains available for host recovery; it is not rewritten across the remote structural edit.
  
  Keep defined-name formulas and scope in native XLSX. The engine converts Excel's future-function, LET binding, and LAMBDA parameter prefixes without changing quoted text or reference names. Formula-name conversion reuses the document engine or releases a temporary instance; range-only workbooks do not load one.

- [#794](https://github.com/chh-ay/sheetwrite/pull/794) [`591b0a7`](https://github.com/chh-ay/sheetwrite/commit/591b0a75626aad87d4e7b6447602883088d5e8e2) Thanks [@chh-ay](https://github.com/chh-ay)! - The sheet tab menu follows Excel's: Insert, Rename, Move or Copy…, Tab color, Hide and Remove.
  
  - **Insert** adds a sheet before the tab. `AddSheetInput.index` sets the position of a new sheet.
  - **Move or Copy…** opens a dialog that moves a sheet before another one, or copies it with "Create a copy". The new `grid.copySheet(id, { index?, name? })` makes the copy and returns its result, whose `sheet` is the copy's ID, as `addSheet` does: it is named like `Sales (2)`, references to the sheet itself refer to the copy, its tables get new names (`Sales` becomes `Sales2`) and its sheet-scoped names come along.
  - **Tab color** colors a tab with one of Excel's standard colors, or No Color. The new `grid.setSheetTabColor(id, color)`, `Sheet.tabColor` and `SheetSnapshot.tabColor` hold it, the `setSheetMeta` operation takes `tabColor`, and XLSX files read and write it.
  - Ctrl+PageDown and Ctrl+PageUp switch to the next and previous visible sheet, and so do Excel for the web's Ctrl+Alt+PageDown and Ctrl+Alt+PageUp, because browsers keep Ctrl+PageDown and Ctrl+PageUp for their own tabs. They are the new rebindable keyboard actions `nextSheet` and `previousSheet`. A host binding that already uses these keys now raises `shortcut-conflict`.

- [#500](https://github.com/chh-ay/sheetwrite/pull/500) [`6ec955a`](https://github.com/chh-ay/sheetwrite/commit/6ec955a0d74c229dfc7eeeb61631b02f69b101d4) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas can use the defined names of a linked workbook, as Excel does: `Budget.xlsx!Total`, `'C:\Reports\Budget.xlsx'!Total`, or `[Budget.xlsx]Annual!Total` for a name of one sheet. A name shows the saved values of the cells it refers to, and `#REF!` when the link does not hold it.
  
  - `ExternalLink.names` (type `ExternalLinkName`: `name`, `refersTo` and an optional `sheet`) keeps the names of a link in snapshots. `validateWorkbookSnapshot` checks their shape.
  - The store gives each name to the engine as a defined name spelled as formulas write it (`'[Budget.xlsx]'!Total`), whose references name the link's sheets. Both engines resolve every spelling of a link name to it, without case or folder.
  - XLSX import reads the `definedNames` of each external link part and turns `[1]!Total` into `Budget.xlsx!Total`; before, such formulas were kept as text. Export writes `[1]!Total` and the names back.
  - Change Source and Break Link also cover formulas that use a name of the link.

- [#294](https://github.com/chh-ay/sheetwrite/pull/294) [`f1609ee`](https://github.com/chh-ay/sheetwrite/commit/f1609ee5e6ffb6a77226780a94827e2fcc493ec5) Thanks [@chh-ay](https://github.com/chh-ay)! - **Behaviour change:** XLSX and CSV/TSV aborts reject with `signal.reason`, not with a `SheetwriteError` that has `code: "aborted"`.
  
  - `fromXlsxWorkbook`, `fromXlsxWorkbookFile`, `fromXlsxTable`, `toXlsxWorkbook`, `toXlsxTable`, their streams, `buildXlsxModel`, and the CSV/TSV parse and export functions reject, throw or error with `signal.reason` after the signal fires. An abort is not a failure, so it is never a `SheetwriteError`.
  - `parseCsv`, `parseTsv` and `fromCsv` now check `signal` too: before the scan and once per 1,024 records.
  - The XLSX codec checks the signal once per ZIP entry, worksheet and chunk of cells, also while it builds the snapshot. An aborted import keeps no partial snapshot.
  
  **Upgrade checklist:** if your code tells an aborted XLSX or CSV/TSV call apart with `error.code === "aborted"`, check `signal.aborted` (or `error === signal.reason`) instead. Persistence and IndexedDB storage still use `code: "aborted"`.
  
  Changed: aborted XLSX and CSV/TSV calls reject with `signal.reason`, not a `SheetwriteError` with code `aborted`; check `signal.aborted` instead.

- [#460](https://github.com/chh-ay/sheetwrite/pull/460) [`d83d1bc`](https://github.com/chh-ay/sheetwrite/commit/d83d1bc1c43941523448322e04de2f190ca4d9e7) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot value fields get a number format (`PivotValueField.numberFormat`), as Excel's Value Field Settings › Number Format. The grid paints it on the field's value cells, subtotals and grand totals included, and dashboards show it. The field list has **Number Format…** in each value field's actions menu. A new value field stays General, as in Excel. XLSX export writes it as the `dataField` `numFmtId`, and import reads it.

- [#394](https://github.com/chh-ay/sheetwrite/pull/394) [`2251d6e`](https://github.com/chh-ay/sheetwrite/commit/2251d6eab0951e556c13fa9a5c8bf1639608dd0d) Thanks [@chh-ay](https://github.com/chh-ay)! - Write saved queries to XLSX as Power Query M and read them back. Pass
  `powerQuery: await loadPowerQueryCodec()` to `toXlsxWorkbook` and
  `fromXlsxWorkbook`. Export writes a DataMashup part, plus a workbook connection
  and a query table for each output table. Import parses supported M members into
  saved queries and never evaluates M. Other members stay in the kept part and are
  reported with a new `query-loss` warning. Without a codec, a kept DataMashup is
  written back only while the saved queries are unchanged since import.

- [#417](https://github.com/chh-ay/sheetwrite/pull/417) [`1d49097`](https://github.com/chh-ay/sheetwrite/commit/1d49097901768723e2bd0e880ee0e33256e0a958) Thanks [@chh-ay](https://github.com/chh-ay)! - Add the Data › Get Data, Refresh All and Queries & Connections commands to the
  ribbon, the compact ribbon and the toolbar. `createQuerySession` shows them
  through `registerQueryCommands`, and `dispose` removes them. Refresh All
  cancels a running refresh when pressed again. The Queries & Connections panel
  loads as its own chunk; it edits the source, output table and supported steps
  as short text lines and saves through the engine check. XLSX import with a
  Power Query codec records unsupported members on the kept DataMashup graph
  (`XlsxSourceGraph.unsupportedQueries`), and the panel lists them read-only.

- [#398](https://github.com/chh-ay/sheetwrite/pull/398) [`d59c5e6`](https://github.com/chh-ay/sheetwrite/commit/d59c5e693a45fd51392d3f1fa48f91548c4e1b7e) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort round trips with XLSX as in Excel.
  
  - An in-place sort of a table body records the table `sortState` in the same transaction, so Excel shows the sort on the table.
  - An imported worksheet `sortState` is kept as `Sheet.sortState` and written back on export, but no longer applied as a view sort: Excel writes it after a sort whose cells it already moved. A live view sort comes only from Sheetwrite's own metadata.
  - Removed: the "sortState did not cover every Sheetwrite data row" import warning; an imported worksheet `sortState` is now kept whatever rows it covers.
  - On export, a kept worksheet `sortState` that no longer fits the sheet is dropped with an `unsupported-feature` warning.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - A typed value that a data validation rule rejects now shows Excel's error alert instead of disappearing without a word. A Stop alert offers Retry and Cancel, a Warning alert Yes, No and Cancel, and an Information alert OK and Cancel, as in Excel. Retry and No return to the entry with its text selected; Yes and OK keep the value; Cancel drops it. The alert shows the rule's title and message, or Excel's default text. A formula is checked by its result. A rule whose alert is off (`policy: "allow"`) stores the value without a word.
  
  `DataValidationRule` gains Excel's Error Alert and Input Message fields: `errorStyle` (`"stop"`, `"warning"` or `"information"`), `errorTitle`, `showInputMessage`, `inputTitle` and `inputMessage`. `helpText` is the error message. The input message shows beside a selected cell of the rule, as in Excel, and screen readers hear it as the cell's description.
  
  XLSX import and export keep every one of these fields. Before, a file's input message and error message were reduced to one text, and titles and the Information style were lost.

- [#462](https://github.com/chh-ay/sheetwrite/pull/462) [`50eb898`](https://github.com/chh-ay/sheetwrite/commit/50eb89857ce7791003eb8a7e200682396ce7fd83) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbooks keep the saved values of linked workbooks, and XLSX files keep their external links ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). A snapshot holds them in `workbook.externalLinks`: for each linked workbook, its file name (`book`), its location (`target`) and the saved cells of its sheets (`ExternalLink`, `ExternalLinkSheet`, `ExternalLinkCell`, `ExternalLinkValue`). The store gives them to the engine before formulas load, so `[Budget.xlsx]Annual!C10` shows the saved value in both engines. `validateWorkbookSnapshot` checks the shape of the links only (unique book names, targets, named sheets with cell arrays). The store checks each saved cell when it loads the snapshot, and an invalid cell fails the load with `invalid-snapshot`.
  
  XLSX import reads Excel's external link parts. Formulas that read a link, such as `'[1]Annual Plan'!C10` in the file, stay live as `'[Budget 2024.xlsx]Annual Plan'!C10`; before, they were kept as text. XLSX export writes the `[n]` form back. An unchanged link part is written byte for byte, a changed link is written from its saved values, and a workbook that a formula names without a link gets a link with no values. Formulas that name a defined name of another workbook, and DDE and OLE links, are still kept as text or dropped with a warning, as before.

- [#288](https://github.com/chh-ay/sheetwrite/pull/288) [`d0262cd`](https://github.com/chh-ay/sheetwrite/commit/d0262cd7dabe4e886aa2e0234b6e1ee8c6e6507e) Thanks [@chh-ay](https://github.com/chh-ay)! - Read and write Excel charts. `fromXlsxWorkbook` reads column, bar, line, area, pie, doughnut and scatter charts into `Sheet.charts`, with their series ranges, titles, axis titles, legend and anchor. `toXlsxWorkbook` writes `Sheet.charts` as chart parts that Excel and LibreOffice open. Cell edits keep these charts. Charts that the chart model cannot hold, for example 3-D or stacked charts, stay kept parts and emit an `unsupported-feature` warning.
  
  Chart import reads each part once per drawing and stops reading chart parts when the sheet reaches its chart limit. Repeated frames and frames beyond the limit stay preserved with a warning. Two-cell anchor sizing uses the defined column widths and row heights instead of walking every cell in the span.

### Patch Changes

- [#318](https://github.com/chh-ay/sheetwrite/pull/318) [`3644d27`](https://github.com/chh-ay/sheetwrite/commit/3644d278220a06a4701bb53e9ad98efb5a108353) Thanks [@chh-ay](https://github.com/chh-ay)! - Remove redundant formula-transfer work, share criteria aggregation rules, and remove unused XLSX and declaration code. Correct engine safety and XLSX ownership comments without changing public behavior.

- [#722](https://github.com/chh-ay/sheetwrite/pull/722) [`33ebd56`](https://github.com/chh-ay/sheetwrite/commit/33ebd56cc16a131f4e6055a43185e8166e40fe0d) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes the fields of `XlsxModel` and `XlsxModelCell`, and what `buildXlsxModel` returns and throws.

- [#481](https://github.com/chh-ay/sheetwrite/pull/481) [`7a7ba88`](https://github.com/chh-ay/sheetwrite/commit/7a7ba88f7c7f17b9527aa4384a4073899e0372b7) Thanks [@chh-ay](https://github.com/chh-ay)! - Hosts can update, re-point and break external workbook links ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). The commands load only from `@sheetwrite/core/external-links`, so an application that does not import them carries none of their code:
  
  - `updateExternalLinks(grid, resolve, books?)` asks the host's `ExternalLinkResolver` for the current values of each link, as Excel's "Update Values" does. It saves them in one undoable change and returns a status per link: `updated`, `unavailable` (the resolver gave `null`) or `failed`.
  - `changeExternalLinkSource(grid, book, { book, target })` points the formulas that name a workbook at another one, as "Change Source" does, and keeps the saved values until the next update.
  - `breakExternalLinks(grid, books)` replaces the formulas that read those workbooks with their values and removes the links, as "Break Link" does.
  - `listExternalLinks(grid)` returns the links. The entry also exports the formula-text helpers for external references (`rewriteExternalSheets`, `externalSheetText`, `formulaContainsExternalReference`, `formulaCallsExternalData`), which the XLSX codec now uses.
  
  A new document operation, `{ op: "setExternalLinks"; links }`, replaces the saved values of all links. It is undoable, syncs to collaborators, persists, and is restored with a workbook version. Excel clears Undo after "Update Values" and "Break Link"; Sheetwrite keeps them undoable, and an undo restores both the links and the formulas.
  
  In both engines, a formula that names a linked workbook reads the link as soon as it is added, also when the formula was entered first. `CellStore.removeExternalSheet(book, sheet)` removes a link sheet, and formulas that read it show `#REF!` and keep their text.

- [#915](https://github.com/chh-ay/sheetwrite/pull/915) [`7cfaa3a`](https://github.com/chh-ay/sheetwrite/commit/7cfaa3a0c371c8fbf91b83225b341981d06624b5) Thanks [@chh-ay](https://github.com/chh-ay)! - A new column type, `general`, reads what a user types as Excel's General format does: `42` is a number, `15%` is 0.15 shown as `0%`, `$4.50` is 4.5 shown as `$#,##0.00`, `1/15/2026` is a date shown as `m/d/yyyy`, `9:30 PM` is a time, and `'007` is the text `007`. New sheets, `addSheet` without `columns`, the empty columns right of a sheet's own, XLSX imports without one number format per column, and an adapter's column without `type` are `general`. Before, they were `text`, so a typed number or date in a new sheet or an opened XLSX file stayed text, and `SUM` skipped it. A column typed `text` still keeps typed text.

- [#294](https://github.com/chh-ay/sheetwrite/pull/294) [`f1609ee`](https://github.com/chh-ay/sheetwrite/commit/f1609ee5e6ffb6a77226780a94827e2fcc493ec5) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX and CSV failures stay small:
  
  - An XLSX error message keeps at most 8 KiB of text from the file, from the start and the end, and keeps the decoding error as its `cause`.
  - One XLSX conversion reports at most 64 warnings to `onWarning`.
  - `DelimitedTextOptionsError.context` keeps a number option value, or only `valueType` for any other value, never a copy of it.
  - A registered XLSX backend name in a failure context is cut to 256 characters.

- [#1336](https://github.com/chh-ay/sheetwrite/pull/1336) [`412c995`](https://github.com/chh-ay/sheetwrite/commit/412c995674becd8a3d4916a3b42edb85f7eb2ea8) Thanks [@chh-ay](https://github.com/chh-ay)! - An add-on whose code chunk fails to load, for example after a dropped network request, now loads it again on the next use instead of failing for the rest of the page's life. The XLSX call that started the failed load rejects with the load error, and the next XLSX call loads the codec again. The charts add-on reports the failure with a console warning instead of an unhandled promise rejection; the chart mounted during the failed load stays empty, and the next chart loads the drawing code again.

- [#388](https://github.com/chh-ay/sheetwrite/pull/388) [`b549147`](https://github.com/chh-ay/sheetwrite/commit/b549147b27a46393ececb62accbac54a8ca0d5a6) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables can use fields from related tables ([#229](https://github.com/chh-ay/sheetwrite/issues/229)).
  
  - New pivot source `{ model: { table, fields } }`. `table` is the base (many-side) table; each field names a table and column by stable IDs. A field's table must be the base table or a table that the base reaches through many-to-one relationships.
  - The output equals a pivot over the lookup-flattened table: an unmatched or blank key gives a blank related value, and an error in a many-side key carries that error. A duplicate one-side key or a key type mismatch shows `#VALUE!`; a missing table, column or relationship shows `#REF!`.
  - The full engine reads related values through sorted key indexes built for each pivot rebuild, and keeps no index or row map between recomputes. An edit in a related table rebuilds the pivot.
  - XLSX export keeps a model pivot in Sheetwrite metadata and warns, because Excel needs a data-model binary for it.

- [#913](https://github.com/chh-ay/sheetwrite/pull/913) [`12be563`](https://github.com/chh-ay/sheetwrite/commit/12be5639408dc351479b6a9d8fa5366cee533f05) Thanks [@chh-ay](https://github.com/chh-ay)! - Data validation reads each list source once per check. Before, each list rule read its source again, one cell at a time, for each checked cell, and a typed entry was checked twice. With 300 list rules over a column, one entry read about 20 million cells, and a fill took minutes.
  
  - The grid's check of an entry and the store's check when it is written are one check, as are the checks of a paste that keeps the target's rules. Each reads a source with one window read and compares an entry with a set of its items.
  - A sheet holds at most 1,000 validation rules, exported as `MAX_VALIDATION_RULES`. The XLSX reader drops the rules past it with a `validation-loss` warning. Snapshots past it are refused, and so is an operation that would add a rule past it, from this grid or a peer.
  - A transaction's data validation has a budget, counted in rule tests, list cells read and formula results. A transaction that needs more is refused with a `resource-limit` issue whose `resource` is `"validation-checks"`.

- [#498](https://github.com/chh-ay/sheetwrite/pull/498) [`0069438`](https://github.com/chh-ay/sheetwrite/commit/006943813203de185a6167146506d4647e581557) Thanks [@chh-ay](https://github.com/chh-ay)! - A chart over a worksheet pivot (`ChartDefinition.pivot`) plots the pivot's leaf items, as an Excel PivotChart does. Before, it showed only on dashboards. The categories are the leaf row items, with the outer items joined into each label (`East / Retail`), and each value field, for each column item, is one series. Subtotals and grand totals are never points, in compact and tabular layout. The chart follows the pivot's fields, filters and source edits, `pivotValues` picks the values it plots, and it keeps no values of its own.
  
  - The full engine computes a copy of the pivot for its charts, without totals and without cells: core anchors the copy right of the last column, and a pivot anchored right of the last column of its sheet places no output.
  - The code that reads charts over pivots loads with the first such chart. A change event names the charts when it has loaded; that event has no `epoch`.
  - With the active cell in a worksheet pivot, Insert › Charts › PivotChart adds a chart over that pivot to the right of its output.
  - XLSX export writes the chart with the values it plots, and import reads it back as a chart over the pivot.

- [#356](https://github.com/chh-ay/sheetwrite/pull/356) [`8ebfd62`](https://github.com/chh-ay/sheetwrite/commit/8ebfd62869f3bce4eb86123520ea0e155247707e) Thanks [@chh-ay](https://github.com/chh-ay)! - Write cell formulas with Excel's future-function and local-binding prefixes, including LET, LAMBDA, XLOOKUP, FILTER and SORT, and remove those prefixes on import. Cells and defined names now share the engine converter, including the A1# spill spelling.
  
  Convert each workbook's distinct formulas in one batch instead of crossing the JavaScript-to-WASM boundary for every cell. Reuse an initialized engine or retire a temporary conversion instance. Formula-free workbooks, including workbooks with only range names, do not load an engine.

- [#1331](https://github.com/chh-ay/sheetwrite/pull/1331) [`615d45a`](https://github.com/chh-ay/sheetwrite/commit/615d45a7a39487f59d3d0e8eddf5f4662e63bd75) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading `@sheetwrite/xlsx` without the grid is faster and uses less memory: the codec takes the core values it needs from the internal `@sheetwrite/core/codec` entry point instead of the main entry point, so it no longer loads the grid, the canvas painters and the rest of the UI. A process that only converts or refuses XLSX files loads 83 modules instead of 198.

- [#914](https://github.com/chh-ay/sheetwrite/pull/914) [`39467cc`](https://github.com/chh-ay/sheetwrite/commit/39467ccb6246ac0ad1d8e3cc8598ca01ad856185) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export now marks formulas whose result is an array, such as `=SEQUENCE(3)`, `=FILTER(...)` or `=A1:A3`, as Excel dynamic arrays, so Excel spills them instead of showing `=@SEQUENCE(3)` and one value. Each such cell gets `cm="1"` and `<f t="array">`, and the workbook gets the `xl/metadata.xml` part, as Excel 365 writes them. Exporting a grid also writes each spill's range and the values it shows in the cells it covers. Formulas with one value stay plain, and a workbook without array formulas has no metadata part.
  
  XLSX import reads Excel's dynamic arrays as formulas that spill again, without the cached values of the cells they cover. Legacy array formulas (Ctrl+Shift+Enter, `t="array"` without `cm`) are still kept as text with a warning.
  
  The engines have two new exports for this: `xlsxArrayFormulas` and the `CellStore` method `spillRanges`. Core's `XlsxFormulaEngine` has the matching `arrayFormulas(formulas)`.

- [#1333](https://github.com/chh-ay/sheetwrite/pull/1333) [`6338fa3`](https://github.com/chh-ay/sheetwrite/commit/6338fa3e40d61bd9b36db7582ba1504b8e932cbe) Thanks [@chh-ay](https://github.com/chh-ay)! - `toXlsxWorkbook` deflates a worksheet longer than 1 MiB as it writes it, instead of keeping the whole sheet XML and a copy of it until the archive is assembled. Export uses less memory and writes the same bytes.

- [#1048](https://github.com/chh-ay/sheetwrite/pull/1048) [`aea012c`](https://github.com/chh-ay/sheetwrite/commit/aea012ca6e384e968257292746b97f9635a364be) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes cells faster. Each cell style is looked up once per column and style, and text that needs no XML escaping is not copied. The output bytes do not change.

- [#1066](https://github.com/chh-ay/sheetwrite/pull/1066) [`6d8ed2a`](https://github.com/chh-ay/sheetwrite/commit/6d8ed2ae2754752e924af76e934590e80648ae07) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import parses worksheet XML faster. Text and attribute values are counted against `maxXmlTextBytes` only when they could pass it, and text with only the five predefined XML entities is decoded in one pass. The limits, errors and imported values do not change.

- [#789](https://github.com/chh-ay/sheetwrite/pull/789) [`309acef`](https://github.com/chh-ay/sheetwrite/commit/309aceff9b9c2c9675dcabf5d740153c68593751) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX files with a sheet named History open and save again. Since 0.7.0 refuses History as a new sheet name, reading or writing such a file failed with `reserved`; only a rename refuses the name now, as in Excel.

- [#439](https://github.com/chh-ay/sheetwrite/pull/439) [`2493222`](https://github.com/chh-ay/sheetwrite/commit/2493222a57c88440c474988c15496329423a29d1) Thanks [@chh-ay](https://github.com/chh-ay)! - Read worksheets with very many outlined rows or column declarations in linear time. An outline over every sheet row no longer throws `RangeError`, isolated outlined rows no longer cost one scan of all outlined rows per group, and overlapping `<col>` declarations resolve each column once instead of expanding every declaration to all its columns.

- [#1051](https://github.com/chh-ay/sheetwrite/pull/1051) [`44692b9`](https://github.com/chh-ay/sheetwrite/commit/44692b9f0fe8fa3295aa5d735cef747cd9f0e1fe) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import is faster: the reader checks the snapshot it builds with direct reads instead of proving every field of its own objects again, with the same schema, reference and size checks. Snapshot validation also accepts plain cells without building paths or reading property descriptors a second time. Core gains an internal `@sheetwrite/core/codec` entry point for Sheetwrite's own codecs, with no compatibility promise.

- [#437](https://github.com/chh-ay/sheetwrite/pull/437) [`3cae550`](https://github.com/chh-ay/sheetwrite/commit/3cae550ebd662fec0dfba8ab76f906364de4b7c4) Thanks [@chh-ay](https://github.com/chh-ay)! - Import a workbook that Excel re-saved after a sheet was inserted before a known sheet. Each worksheet first takes the Sheetwrite metadata of the same name, and only unclaimed metadata is matched by position, so the inserted sheet gets a new identity instead of sharing one with the known sheet. Generated sheet IDs avoid every ID that the metadata keeps, and cell fields are restored from the same metadata sheet as the identity.

- [#641](https://github.com/chh-ay/sheetwrite/pull/641) [`0e7fcde`](https://github.com/chh-ay/sheetwrite/commit/0e7fcdeeb5fbd27e9f36b13d7448368b5bc2053b) Thanks [@chh-ay](https://github.com/chh-ay)! - Batch XLSX formula conversion now passes one joined string and cumulative UTF-16 ends into the engine and returns only the changed formulas. Unchanged strings stay in JavaScript, which removes the per-formula WASM string transfer cost on XLSX export ([#624](https://github.com/chh-ay/sheetwrite/issues/624)).
  
  Breaking for direct engine callers: `convertXlsxFormulas(sources, exporting)` becomes `convertXlsxFormulas(sources.join(""), ends, exporting, changedIndices)`. Each end is the sum of JavaScript string lengths through that source, so a surrogate pair counts as two units. `changedIndices` is a `Uint32Array` with at least one slot per source; the call returns only the changed formulas and writes their input positions to the front of `changedIndices`. Empty input passes `""` and empty arrays.
  
  Before:
  
  ```js
  const converted = engine.convertXlsxFormulas(sources, true);
  ```
  
  After:
  
  ```js
  let end = 0;
  const ends = Uint32Array.from(sources, (source) => (end += source.length));
  const changedIndices = new Uint32Array(sources.length);
  const changed = engine.convertXlsxFormulas(sources.join(""), ends, true, changedIndices);
  const converted = sources.slice();
  changed.forEach((formula, position) => { converted[changedIndices[position]] = formula; });
  ```
  
  The scalar `formulaToXlsx` and `formulaFromXlsx` exports are removed. Use the batch call with one source, `exporting` set to `true` or `false`, and keep the source when the result is empty. Core's `XlsxFormulaEngine.convert` keeps its array interface.

- [#496](https://github.com/chh-ay/sheetwrite/pull/496) [`380f3d5`](https://github.com/chh-ay/sheetwrite/commit/380f3d5a3fac92da7e0389c099a8f27d91e5b90e) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes the current output of a pivot it keeps in Sheetwrite metadata, such as a pivot over the data model with measures, as cells at the pivot's place with its number formats, so Excel shows the values ([#495](https://github.com/chh-ay/sheetwrite/issues/495)). Sheetwrite reopens the pivot live, removing those cells on import unless another application changed them. The pivot keeps its one export warning, which now says its values were written as cells.

- [#908](https://github.com/chh-ay/sheetwrite/pull/908) [`4e6989c`](https://github.com/chh-ay/sheetwrite/commit/4e6989c522f02db312f4be99696e7c5c3d18900c) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX file with a data validation formula longer than 255 characters now opens. Excel keeps these formulas within 255 characters, but other tools write longer ones. The reader drops such a rule with a `validation-loss` warning, as it drops a conditional format whose formula is too long. Before, the whole import failed with "imported invalid workbook snapshot". `@sheetwrite/core` exports the limit as `MAX_VALIDATION_FORMULA_LENGTH`.

- [#488](https://github.com/chh-ay/sheetwrite/pull/488) [`3c3508b`](https://github.com/chh-ay/sheetwrite/commit/3c3508b3bc3c6182b53c3fd68c92d0c66035ca2f) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import keeps a data model that has measures but no relationships ([#230](https://github.com/chh-ay/sheetwrite/issues/230)). Such a model is written to the Sheetwrite metadata part; on import, its measures were dropped.

- [#1092](https://github.com/chh-ay/sheetwrite/pull/1092) [`b76badc`](https://github.com/chh-ay/sheetwrite/commit/b76badc89481ced587534f2f7f69480d88d9c118) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export takes a `compression` option. The default, `"deterministic"`, keeps the bundled `fflate` codec and the same bytes as before in every runtime. `"native"` compresses with the runtime's `CompressionStream` where it has one: export is faster, the file holds the same parts, but the compressed bytes differ between runtimes.

- [#1047](https://github.com/chh-ay/sheetwrite/pull/1047) [`18128e0`](https://github.com/chh-ay/sheetwrite/commit/18128e07f9b430185c62ec6342e5013a8c842f49) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX import inflates ZIP entries with the runtime's `DecompressionStream` when it has one and checks CRC-32 eight bytes at a time. The files that import, the errors and the limits stay the same.

- [#631](https://github.com/chh-ay/sheetwrite/pull/631) [`7bae879`](https://github.com/chh-ay/sheetwrite/commit/7bae879e80547096da9703d4112818a68e1babcd) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export no longer sends plain formulas (only cell and range references, numbers, quoted text and operators) through the formula engine to write their Excel spelling, since the engine returns them unchanged. This brings back most of the export time lost in 0.7.0 on workbooks with many formulas ([#624](https://github.com/chh-ay/sheetwrite/issues/624)).

- [#616](https://github.com/chh-ay/sheetwrite/pull/616) [`333e25e`](https://github.com/chh-ay/sheetwrite/commit/333e25e93ad773995feb137154dcddc4d170fa1a) Thanks [@chh-ay](https://github.com/chh-ay)! - The XLSX reader and writer are split into internal modules by job, with no change to the public interface or to conversion results (part of [#251](https://github.com/chh-ay/sheetwrite/issues/251), [#252](https://github.com/chh-ay/sheetwrite/issues/252), [#253](https://github.com/chh-ay/sheetwrite/issues/253) and [#254](https://github.com/chh-ay/sheetwrite/issues/254)). Workbook loading, worksheet row streaming, worksheet metadata, tables, hyperlinks, validation and conditional formats, sidecar restore and sheet assembly each have their own module; `readWorkbook` and `writeSheet` now only run the stages in order. Index lookups that used non-null assertions now bind checked records, and the defined-name parser is named `parseNativeDefinedNames`.

- [#439](https://github.com/chh-ay/sheetwrite/pull/439) [`2493222`](https://github.com/chh-ay/sheetwrite/commit/2493222a57c88440c474988c15496329423a29d1) Thanks [@chh-ay](https://github.com/chh-ay)! - Escape the content type of each retained part in `[Content_Types].xml`, so a type such as `application/x-a&b` saves as valid XML. A persisted part graph whose relationships do not parse or point outside the package is dropped with a warning on save, as a graph with a bad checksum is, instead of failing the save.

- [#440](https://github.com/chh-ay/sheetwrite/pull/440) [`9cb1efc`](https://github.com/chh-ay/sheetwrite/commit/9cb1efc8dfc7a029a9e37c1bde052b8db314bf46) Thanks [@chh-ay](https://github.com/chh-ay)! - One owner inside the XLSX package for each format rule that the reader, writer, pivot, Power Query and preservation code shared as copies (part of [#250](https://github.com/chh-ay/sheetwrite/issues/250)): OOXML namespaces, the metadata sheet markers and column width units (`format.ts`), A1 cell and range parsing and formatting (`cell-reference.ts`, on core's `cellA1` and `rangeA1`), ISO 8601 date serials, OPC relationship part names, sheet growth and column keys. Pivot `d` items now read with the cell rule: only a date-time without a zone gets UTC, so a date-only item no longer depends on a runtime accepting `2024-01-01Z`. Pivot ranges accept any row number the reader accepts.
  
  `buildXlsxModel` now reads the same table projection as the bounded table writer (visible columns, merges, header row and styles), in bounded windows instead of one window over the whole sheet, and applies the writer's `maxMerges` limit.

- [#322](https://github.com/chh-ay/sheetwrite/pull/322) [`487e7f7`](https://github.com/chh-ay/sheetwrite/commit/487e7f7262f7fccd92f3d8a213be8130ce525861) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbook import expands shared formulas in the engine, with its copy rule, the one that paste and fill use (part of [#250](https://github.com/chh-ay/sheetwrite/issues/250)). Import still works before `initSheetwrite()`: it borrows an initialized engine or uses a temporary one, as formula conversion does. Expanded formulas change where the old rule differed:
  
  - Whole columns and rows move: a shared `=SUM(A:A)` one column right is `=SUM(B:B)`. Before, it stayed `=SUM(A:A)`.
  - A reference moved past `XFD` or row 1048576 is `#REF!`, as is a range with any corner off the sheet: `=SUM(#REF!)` instead of `=SUM(#REF!:A1)`.
  - A name past the last column, such as `XYZ1`, stays a name.
  
  A shared-formula master that the engine's lexer cannot read has no copy rule. Each other cell of its group then keeps the formula text its writer stored on it, if any, and otherwise the master's text. Import reports an `unsupported-feature` warning for each such cell.
  
  `withXlsxFormulaEngine` in `@sheetwrite/core` replaces the unreleased `convertXlsxFormulas`. It runs a callback with the engine's formula conversion, lexer check and copy rule in one engine session.

- [#437](https://github.com/chh-ay/sheetwrite/pull/437) [`3cae550`](https://github.com/chh-ay/sheetwrite/commit/3cae550ebd662fec0dfba8ab76f906364de4b7c4) Thanks [@chh-ay](https://github.com/chh-ay)! - Keep formulas whose table columns have numeric or file-like names, such as `=SUM(Sales[2023])` or `Sales[report.xlsx]`, as formulas on import and export. Before, any `[digits]` or `[name.xlsx]` counted as a reference to another workbook, so the cell became inert text and table formulas were dropped. External-workbook references (`[1]Data!A1`, `[Budget.xlsx]Data!A1`, `'C:\Books\[Budget.xlsx]Data'!A1`) are still neutralized.

- [#1337](https://github.com/chh-ay/sheetwrite/pull/1337) [`8f2014a`](https://github.com/chh-ay/sheetwrite/commit/8f2014af7c478e5ac51a457573b2b879ac110291) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX file with a broken style part (a style attribute that is not a whole number, a custom number format without an id or code, a style that names a missing font, fill or border, or a cell that names a missing style) is now refused with the same "invalid XLSX workbook" error as every other malformed part, instead of an error worded differently.

- [#1335](https://github.com/chh-ay/sheetwrite/pull/1335) [`efa9ffa`](https://github.com/chh-ay/sheetwrite/commit/efa9ffa33ac37f67c3f39bb01500e9358e6660ed) Thanks [@chh-ay](https://github.com/chh-ay)! - An Excel data model whose connection names a worksheet table in another Unicode form, such as "Ä" typed as one character or as "A" with a combining diaeresis, now finds that table, so its relationships are imported. The XLSX reader compares every table name with core's table-name key (NFC, then letter case ignored), which the internal `@sheetwrite/core/codec` entry point now exports.

- [#968](https://github.com/chh-ay/sheetwrite/pull/968) [`75cbd4c`](https://github.com/chh-ay/sheetwrite/commit/75cbd4c97d2385584da1b65f0ad4772044fa303a) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes a `text` column in Excel's Text format `@`, and import reads a column in `@` as a `text` column. Before, a `text` column came back from a round trip as `general`, so a typed `007` became the number 7.
- Updated dependencies: @sheetwrite/core@0.7.0

## 0.6.1

### Patch Changes

- [#233](https://github.com/chh-ay/sheetwrite/pull/233) [`724f4ab`](https://github.com/chh-ay/sheetwrite/commit/724f4ab6578cf5e8f324ddaf26e050f3d2d57075) Thanks [@chh-ay](https://github.com/chh-ay)! - Reduce temporary allocations during XLSX export and reject excessive archive expansion before reading local file headers.

- [#233](https://github.com/chh-ay/sheetwrite/pull/233) [`724f4ab`](https://github.com/chh-ay/sheetwrite/commit/724f4ab6578cf5e8f324ddaf26e050f3d2d57075) Thanks [@chh-ay](https://github.com/chh-ay)! - Parse worksheets of 64 KiB or less in one step, so imports and rejects of small workbooks take less time.
- Updated dependencies [[`c29a25a`](https://github.com/chh-ay/sheetwrite/commit/c29a25a65c4ff01ae32ad89fc6b32dde4798ffde)]:
  - @sheetwrite/core@0.6.1

## 0.6.0

### Minor Changes

- 81e45e3: Add three cell style fields: `fontFamily` (with the theme font as fallback), `verticalAlign` (`top`, `middle` or `bottom`), and a per-cell `numberFormat` that overrides the column's format; `General` opts a cell out of it. Paint, column auto-fit, snapshots, clipboard and hyperlink styles all honor them, and `isCellFontFamily` exposes the font-name rule. XLSX import and export round-trip all three: a column that mixes number formats keeps each cell's format instead of dropping them, and only fonts other than the workbook default become a cell `fontFamily`.
- 0b5cc2d: Add iterative calculation for circular references, as in Excel. The new `setCalculation` document operation sets `{ iterate, maxIterations, maxChange }`. The defaults are the Excel defaults: off, 100 iterations, and a maximum change of 0.001. When iteration is off, a circular reference shows `#CYCLE!`, as before. When it is on, the engine calculates each circular reference again until no value changes by more than `maxChange`, or until `maxIterations` passes are done. A cycle that does not settle keeps the values of its last pass. Formulas that read a cycle calculate once, after it settles. `OFFSET`, `INDIRECT` and volatile functions work inside a cycle, and a cycle that only `OFFSET` or `INDIRECT` closes also iterates.
  
  The setting is undoable and is part of the workbook snapshot as `workbook.calculation`. Snapshots of workbooks with the default setting do not change. XLSX import reads `iterate`, `iterateCount` and `iterateDelta` from `<calcPr>`, and export writes them. The WASM `CellStore` has the new `setIterativeCalculation` method. Core exports `CalculationSettings`, `DEFAULT_MAX_ITERATIONS`, `DEFAULT_MAX_CHANGE` and `MAX_ITERATIONS`.
  
  The engine finds circular references once per recalculation, only when the dependency check finds a cycle, so workbooks without one do no extra work.
- b6f333c: XLSX import now reads pivot tables into pivot definitions on the sheet that holds them. The reader reads the source range, table or workbook range name, the row, column and value fields, hidden items and page fields as filters, grand totals, subtotals, a descending sort and the compact or tabular layout. Excel `count` becomes `COUNTA` and `countNums` becomes `COUNT`. The reader captures Excel's rendered values as saved pivot output before removing them from ordinary source cells. The default engine shows those values and makes them available to formulas. The full engine calculates fresh output. XLSX export writes saved output back when no fresh rendered values replace it.
  
  When a pivot uses a feature that a pivot definition cannot hold, for example "show values as", Show All Items, a product summary, calculated or grouped fields, value filters, a custom manual item order or the outline layout, the reader keeps the pivot as an opaque part, as before, and gives an `unsupported-feature` warning.
  
  XLSX export writes each pivot as a pivot table part and a pivot cache definition. The cache lists the field names and items from the source cells, has no records and has `refreshOnLoad="1"`, so Excel and LibreOffice calculate the output when they open the file. A pivot that OOXML cannot express, such as a `DISTINCTCOUNT` value or a deleted source, stays only in the Sheetwrite metadata and gives a warning. A workbook without pivots has no extra export cost.
- 5308206: Opening and saving an XLSX file now keeps the parts Sheetwrite does not model: charts, pivot tables, images, VBA projects, customXml, XML maps, data connections, themes and document properties. They are kept as their original compressed bytes in the new `WorkbookSnapshot.workbook.xlsxSource` and written back unchanged. Charts and pivots are dropped with a warning once a cell changes, images once their sheet's rows or columns move, and VBA and customXml always survive. The new `maxPreservedBytes` resource limit (64 MiB by default) bounds the kept data.
  
  Table autofilter rules, sort state, calculated-column formulas and totals-row functions now round-trip through XLSX.
  
  New streaming functions `toCsvStream`, `toTsvStream`, `toXlsxTableStream` and `toXlsxWorkbookStream` return a `ReadableStream<Uint8Array>`, and `fromXlsxWorkbookFile` imports a `Blob` without buffering every part. The existing functions are unchanged.
  
  Import no longer writes the workbook's default font size onto every cell; only cells with a different size get a `fontSize` style.

### Patch Changes

- 8d70aae: Package READMEs and API doc comments link to the restructured documentation pages.
- 60590f9: Keep workbook layout and link text stable when another spreadsheet app saves an XLSX file.
  
  Import cells with no XLSX vertical alignment at the bottom, as Excel shows them. Import centered cells with the Sheetwrite default alignment. Export the Sheetwrite default as centered alignment. This changes how imported Excel cells with no alignment setting appear.
  
  Use the OOXML column width conversion. Keep automatic row heights automatic. Use cell text when a hyperlink has no display text. Export hyperlink colors and underlines in cell styles so other apps can keep them.
  
  Native fixture widths now match what Excel shows. Remove the old extra 5 pixels. The changed widths, in pixels, are: 19 → 14, 25 → 20, 26 → 21, 40 → 35, 44 → 39, 52 → 47, 53 → 48, 60 → 55, 64 → 59, 78 → 73, 85 → 80, 86 → 81, 94 → 89, 107 → 102, 114 → 109, 116 → 111, 119 → 114, 132 → 127, 154 → 149, 156 → 151, 162 → 157, and 171 → 166.
  
  Keep explicit cell font colors and underline settings when a hyperlink has no style. Use the default link look only for font properties the cell does not set.
- 3bdb073: The packages are smaller to install. The code is not minified and stays readable.
  
  - `@sheetwrite/core` is 1.83 MB → 1.55 MB unpacked (387 KB → 350 KB packed), with 214 → 157 files.
  - The packages publish only the type declarations that their entry points use. Core no longer ships 57 internal declaration files (117 KB), and `@sheetwrite/xlsx` no longer ships 8. You cannot import these files through the package `exports`, so no types change.
  - The published JavaScript uses 2-space indentation instead of 4. This saves 155 KB in core and 20 KB in `@sheetwrite/xlsx`.
  - `@sheetwrite/wasm` and `@sheetwrite/formulas` no longer publish `pkg/sheetwrite_wasm_bg.wasm.d.ts` (14 KB each). No entry point refers to it, and `sheetwrite_wasm.d.ts` has the same types.
- 2984b0b: XLSX import now builds the snapshot cells while it reads the worksheet rows, so each cell has one representation in memory instead of two. Restoring Sheetwrite sidecar fields now indexes only the sidecar cells, not all cells. Snapshot validation now finds duplicate cells with sorted numeric keys instead of a set of text keys, builds cell paths only for cells that fail, and counts the bytes of integers without making text. Validation results are the same. On generated 200,000 × 8 and 1,000,000 × 8 workbooks, over seven interleaved rounds for each side, the median import peak RSS went from 1,095 MiB to 800 MiB and from 5,061 MiB to 3,352 MiB (buffered). With `fromXlsxWorkbookFile`, it went from 1,112 MiB to 779 MiB and from 4,475 MiB to 3,336 MiB. The highest candidate run was lower than the median baseline run in all four cases, and the median import time decreased by about 20%.
- 5308206: XLSX import now parses each worksheet from bounded inflated chunks instead of building a whole-worksheet XML tree, and releases parsed cells as soon as the snapshot holds them. On a generated 200,000 × 8 workbook, five interleaved rounds against a baseline given the same early cell release measured median peak RSS 1,254 MiB → 994 MiB (buffered) and 1,068 MiB (`fromXlsxWorkbookFile`); single runs varied by up to about 400 MiB, and the highest candidate run (1,491 MiB) was above the highest baseline run. Character references longer than 31 characters are now rejected wherever they fall in the file.
- Updated dependencies [cbcf0b8]
- Updated dependencies [81e45e3]
- Updated dependencies [92dcd37]
- Updated dependencies [d99f762]
- Updated dependencies [b159a35]
- Updated dependencies [b159a35]
- Updated dependencies [b159a35]
- Updated dependencies [92dcd37]
- Updated dependencies [92dcd37]
- Updated dependencies [b6f333c]
- Updated dependencies [8d70aae]
- Updated dependencies [9dc3ab1]
- Updated dependencies [03ad409]
- Updated dependencies [286ac93]
- Updated dependencies [ec8e0ee]
- Updated dependencies [0b5cc2d]
- Updated dependencies [ec8e0ee]
- Updated dependencies [78665d3]
- Updated dependencies [60590f9]
- Updated dependencies [c56a350]
- Updated dependencies [c0f9c00]
- Updated dependencies [0f36fda]
- Updated dependencies [92dcd37]
- Updated dependencies [c56a350]
- Updated dependencies [3bdb073]
- Updated dependencies [ec8e0ee]
- Updated dependencies [bcfe991]
- Updated dependencies [bcfe991]
- Updated dependencies [2984b0b]
- Updated dependencies [5308206]
  - @sheetwrite/core@0.6.0

## 0.5.4

### Patch Changes

- cb8a609: Remove `sourceMappingURL` comments that pointed to source map files the packages do not publish. Debuggers and bundlers no longer try to load missing maps.
- Updated dependencies [cb8a609]
  - @sheetwrite/core@0.5.4

## 0.5.3

### Patch Changes

- 222a3f8: Publish readable JavaScript again. 0.5.2 removed whitespace from the published files, so stack traces pointed into one long line and the code in `node_modules` was hard to read and debug. Your bundler still minifies your app build. Module paths, exports, and type documentation do not change.
- Updated dependencies [885b764]
- Updated dependencies [222a3f8]
  - @sheetwrite/core@0.5.3

## 0.5.2

### Patch Changes

- 2e4231c: Remove comments and extra whitespace from published JavaScript to reduce package download and installed sizes. Keep module paths, exported names, type documentation, and WebAssembly binaries unchanged.
- Updated dependencies [e09f014]
- Updated dependencies [f836aba]
- Updated dependencies [2e4231c]
  - @sheetwrite/core@0.5.2

## 0.5.1

### Patch Changes

- 7d9b52a: Add checked API examples and links for grid setup, data, synchronization, framework components, engine selection, and XLSX import and export.
- Updated dependencies [1f50d09]
- Updated dependencies [7d9b52a]
- Updated dependencies [edb091d]
  - @sheetwrite/core@0.5.1

## 0.5.0

### Minor Changes

- 4e5b8e2: Align the framework adapters and XLSX integration with the coordinated Sheetwrite 0.5.0 release.

### Patch Changes

- fb505d4: Faster XLSX import with lower peak memory. Worksheet rows and shared strings are read as they are parsed instead of being kept in a full XML tree, start tags and attributes are scanned without regular expressions or temporary arrays, the ZIP checksum loop no longer goes through the iterator protocol, and each cell style is copied once instead of twice. On the 1 MB benchmark workbook, a same-process A/B measured a 38% median improvement (1,675 ms to 1,039 ms) and peak memory fell from 476 MiB to 312 MiB. The imported snapshot is unchanged.
- cb78a4b: Exclude source maps from published library packages to reduce download and install size. Keep maps in local builds for development and size analysis.
  
  Declare only CSS files as side effects in the React, Vue, and Svelte adapters. Bundlers can remove unused JavaScript and keep imported stylesheets.
- e725d98: Support spill references such as `A1#`. A spill reference refers to the current spill of its anchor cell and follows it when the spill changes size. It returns `#REF!` when the anchor holds no spill. Row and column edits move the reference with its anchor. XLSX import and export convert it to and from `_xlfn.ANCHORARRAY`.
- Updated dependencies [a490186]
- Updated dependencies [b2379eb]
- Updated dependencies [fca4622]
- Updated dependencies [be6b618]
- Updated dependencies [ed66b6d]
- Updated dependencies [a9a3c5f]
- Updated dependencies [9915236]
- Updated dependencies [11e9336]
- Updated dependencies [b8dbb50]
- Updated dependencies [a767c8b]
- Updated dependencies [26a3552]
- Updated dependencies [0f4b9da]
- Updated dependencies [d1d34b9]
- Updated dependencies [cf1a10c]
- Updated dependencies [48be92d]
- Updated dependencies [ef2b0f5]
- Updated dependencies [2c03528]
- Updated dependencies [2b5f1eb]
- Updated dependencies [cb12daa]
- Updated dependencies [73cb52a]
- Updated dependencies [4d4b204]
- Updated dependencies [be093cd]
- Updated dependencies [43b0e9c]
- Updated dependencies [7221484]
- Updated dependencies [b54b29a]
- Updated dependencies [e6b6dbb]
- Updated dependencies [e725d98]
- Updated dependencies [eb1c786]
- Updated dependencies [bc7bc53]
- Updated dependencies [59e8d1a]
- Updated dependencies [fdc14ce]
- Updated dependencies [99435f8]
  - @sheetwrite/core@0.5.0

## 0.4.0

### Minor Changes

- Align the framework adapters and XLSX integration with the coordinated Sheetwrite 0.4.0 release.

### Patch Changes

- 55b1f35: Stop exporting implementation-only helpers and types from internal modules, and gate package workspaces against new unused internal exports.
- Updated dependencies [8457eca]
- Updated dependencies [dac694a]
- Updated dependencies [0e09ecc]
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
- Updated dependencies [41f6749]
- Updated dependencies [55b1f35]
- Updated dependencies [b225783]
- Updated dependencies [41f6749]
- Updated dependencies [ce1e404]
  - @sheetwrite/core@0.4.0

## 0.3.1

### Patch Changes

- Correct the XLSX package release metadata and package-specific changelog without changing runtime behavior.
- Updated dependencies
  - @sheetwrite/core@0.3.1

## 0.3.0

### Minor Changes

- e551eb0: Normalize XLSX import, export, option, and resource-limit failures into canonical `SheetwriteError` values, and preserve each `AbortSignal` reason as the cancellation cause.

### Patch Changes

- Updated dependencies [e551eb0]
  - @sheetwrite/core@0.3.0

## 0.2.0

### Minor Changes

- 6ed7572: Harden collaboration, persistence, paged datasource, snapshot, and spreadsheet interchange boundaries; add bounded XLSX import/export with independent producer coverage; improve large-dataset cache behavior and browser rendering; and ship complete framework, database, collaboration, interoperability, and performance showcases.
- 87fadb7: Strengthen collaboration recovery, bounded persistence and paging, snapshot resource enforcement, and framework adapter contracts.

  Replace the optional XLSX implementation with a bounded OOXML codec, broaden workbook fidelity and producer conformance, and add deterministic performance evidence.

  Ship searchable capability-owned evaluation surfaces for framework integration, database lifecycle, collaboration, interoperability, and million-row performance.

### Patch Changes

- Updated dependencies [6ed7572]
- Updated dependencies [87fadb7]
  - @sheetwrite/core@0.2.0
