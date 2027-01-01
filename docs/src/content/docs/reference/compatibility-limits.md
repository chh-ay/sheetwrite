---
title: Compatibility and limits
description: What Sheetwrite supports in each area, every size and resource limit, what happens above it, and how to change it.
menu: Compatibility limits
section: compatibility
order: 10
icon: warning
---

One ceiling from each area, and what happens above it. The sections below list every ceiling.

| Area | Ceiling | Above it |
| --- | --- | --- |
| Formulas | 4,194,304 cells copied from ranges | A function that copies its range values, such as `MEDIAN`, resolves to `#NUM!`; `SUM`, `COUNTIF` and other aggregates have no range limit. |
| Transactions | 10,000 operations | The transaction is rejected. |
| Snapshots | 256 sheets | Loading the snapshot is rejected. |
| Delimited text | 32 MiB of input | Parsing the text throws an error. |
| Sync | 10,000 operations in a remote version | A protocol error, and the client must reload. |

| Area | Supported contract | Boundary |
| --- | --- | --- |
| Data | Eager columnar data or cancellable datasource pages; dense and allocation-lazy paged storage | Full-sheet queries and exports are incomplete until required pages load |
| Formulas | Persisted formula source, A1/range references, spill references, named ranges, references to other workbooks (their saved values), custom functions from `functionsAddon`, every function in the [function reference](/docs/reference/formula-functions/), `LET` and `LAMBDA` within limits, bounded dynamic-array spills, and [volatile functions](/docs/features/formulas/volatile-functions/) that recalculate on every transaction that changes cells | No blanket Excel, Google Sheets or OpenFormula claim; external-data, network, cube, and live-data functions are unsupported |
| Protection | Protected ranges saved with the workbook and enforced in the browser, refusing a whole local transaction or only its protected operations | Never server authorization; remote operations skip the browser's check |
| Collaboration | Your server orders the edits; stable mutation IDs, local edits kept until the server accepts them, ordered remote operations, presence, comments and version history, conservative rebase | No bundled server, CRDT (conflict-free replicated data type), or general OT (operational transformation); your app asks the user when structural or formula edits conflict in a way Sheetwrite cannot settle |
| Worker | `OffscreenCanvas` rendering, with fallback to the main thread when the worker cannot start or stops | Custom function renderers cannot transfer to the worker |
| XLSX | Table interchange plus workbook formulas, styles, merges, dimensions, frozen panes, names, tables, validation, conditional formats, AutoFilter, charts, pivots, linked workbooks, saved queries and Sheetwrite's own data in the file, each as its [compatibility result](/docs/reference/compatibility-results/) states | Workbook features Sheetwrite does not support are warned about, turned into values, kept unread, or dropped; not every Excel detail survives |
| Accessibility | ARIA grid mirror for the visible virtualized window with keyboard-driven updates | The full document is not duplicated into hidden DOM |

Each row states what Sheetwrite promises for that feature, not that it matches Excel or Google Sheets in every detail.

The [detailed compatibility results](/docs/reference/compatibility-results/) link each formula, workbook, clipboard, and XLSX status to its evidence record and exact difference.

The [function reference](/docs/reference/formula-functions/) lists every function with its syntax, known differences from Excel and the checks recorded in Excel, and the categories Sheetwrite does not support. It is generated from the list the engine is tested against.

The tables below describe the owning source definition, not generated API signatures. Ceilings are inclusive unless a row says otherwise. MiB means 1,048,576 bytes. “Compatibility” identifies an external or product boundary; “resource defense” identifies bounded allocation or retained state; “interaction tuning” identifies a non-failing operational default.

## Links and protected ranges that move

In Sheetwrite, notes and links always follow their cells, piece by piece, and protected ranges follow rows and columns. Excel does the same in most cases. We checked it in Excel 16.0 and differ on purpose here, because Excel takes a link or a protection away without saying so:

| Edit | Excel | Sheetwrite |
| --- | --- | --- |
| A part of a link's cells is cut and pasted, moved or pasted over on the same sheet | The link stays on the old cells and is missing on the moved ones | The link moves with its cells and keeps its other cells |
| A row is moved out of the middle of a protected range | The moved row is no longer protected | The moved row stays protected |
| A part of a protected range is cut, or a cut is pasted onto a part of it | Those cells of the range are no longer protected | The range stays as it is; the cut cells are open at their new place |
| The sheet that a link goes to gets a new name | The link keeps the old name and no longer works | The link still goes to the sheet |
| The sheet that a link goes to is removed | The link keeps the name of the removed sheet | The link is marked broken; undo restores it |

An edit that would tear merged cells is refused, such as a cut or a sort of only some of them. Excel refuses some of these edits and unmerges the cells in others. Two moves take merged cells apart: a row or column that lands inside them, as in Excel, and someone else's move of only some of their rows or columns.

## Rendering, interaction, and paged data

| Owner / resource | Default and unit | Why / evidence class | Behavior at the boundary | Supported override |
| --- | --- | --- | --- | --- |
| `GridOptions.overscan` / `DEFAULT_OVERSCAN` | 6 row and visible-column positions per viewport edge | Interaction tuning: keep the virtual paint and ARIA windows close to the viewport | It is not a document ceiling; the window is clipped to available rows/columns | `GridOptions.overscan` or `grid.setOverscan()`; `0` disables the buffer |
| `measureMaxElementHeight` | Measured browser clamp minus 4,096 CSS px; 15,000,000 CSS px fallback | Compatibility: browser layout and scroll-offset clamps vary | Taller logical sheets use scaled scrolling while the DOM sizer stays at the safe clamp | Not configurable |
| `AUTO_FIT_CHUNK_CELLS` | 16,384 cells per store read | Resource defense: bound one synchronous auto-fit read | Larger scans continue in frame-scheduled chunks and commit after the scan | Not configurable |
| `DEFAULT_COL_WIDTH` | 100 CSS px | Interaction tuning: keep synthesized sheet and spreadsheet padding columns consistent | Used for generated columns; it is not a width ceiling | No global setting; supply or update individual column widths |
| [`DEFAULT_SIMPLE_COLUMN_WIDTH`](/docs/api/core-adapter/default-simple-column-width/) | 120 CSS px | Interaction tuning: give adapter-created schemas an explicit usable width | Used only when a simple column omits `width` | `SimpleColumn.width` |
| `DataSourceStorageOptions.chunkRows` / `DEFAULT_PAGE_CHUNK_ROWS` | 4,096 rows per chunk | Resource defense: allocation-lazy page granularity | Chunks allocate on load/edit; a positive non-power-of-two value is rounded up to a power of two | `GridOptions.datasourceStorage.chunkRows` or `SheetwriteStoreOptions.chunkRows` |
| `DataSourceStorageOptions.cacheBytes` / `DEFAULT_PAGED_CACHE_BYTES` | 32 MiB per paged sheet | Resource defense: bound clean cached chunks | Before a new chunk would exceed the budget, the least-recent clean, unpinned chunks are evicted; dirty chunks, painted/frozen cells, reached merge anchors, and their bounded formula closure may exceed it. Bulk reads do not replace viewport protection | `GridOptions.datasourceStorage.cacheBytes` or `SheetwriteStoreOptions.cacheBytes`; `0` disables eviction |
| `DataSourceStorageOptions.dirtyCellLimit` / `DEFAULT_PAGED_DIRTY_CELL_LIMIT` | 1,000,000 sparse local cells per paged sheet | Resource defense: bound dirty overlay memory independently of clean cached chunks | A transaction that would add cell 1,000,001 is rejected atomically with a `paged-dirty-cells` resource-limit issue; rewrites of already-dirty cells do not consume more capacity, and undo and redo are never refused for it | `GridOptions.datasourceStorage.dirtyCellLimit` or `SheetwriteStoreOptions.dirtyCellLimit` |
| `Grid.distinctValues` | 1,000 distinct values | Resource defense: bound the default filter-menu result | Returns the first 1,000 distinct resolved values in first-seen order | Pass `limit`; `0` requests an uncapped scan |
| `UndoManager` | 200 transactions | Resource defense: bound retained undo resources | Pushing entry 201 disposes the oldest undo entry | Not configurable through the public `Grid` API |

The accessibility mirror uses the same virtual window and overscan as the canvas; it has no separate full-document DOM budget. See [datasource paging and storage](/docs/features/data/datasources/#requests-and-pages), [data operations](/docs/features/data/data-operations/), and [the visible-window accessibility limit](/docs/features/accessibility/#limitation-the-mirror-reflects-the-visible-window).

## Formula evaluation

| Owner / resource | Default and unit | Why / evidence class | Behavior at the boundary | Supported override |
| --- | --- | --- | --- | --- |
| `PARSE_RECURSION_LIMIT` | 64 nested levels of functions and parentheses, and 64 calls that follow one another, as in `LAMBDA(x,x)(1)(2)` | Resource defense: bound recursive formula parsing | Deeper syntax is a malformed formula and resolves to `#VALUE!` | Not configurable |
| `FORMULA_RECURSION_LIMIT` | 256 levels of nested expressions in one formula, with the defined names it uses | Resource defense: bound the call stack | A deeper expression resolves to `#NUM!`. A chain of formulas that read one another has no limit | Not configurable |
| DAX nesting | 256 levels in the text of a measure, 512 with the measures it names, and 32 measures that name one another; a chain of operators such as `[a]+[b]+[c]` counts once, however long | Resource defense: bound the call stack, which is also checked before each level | A deeper measure shows `#VALUE!` | Not configurable |
| Calculated field nesting | 64 levels of functions, parentheses and signs; operators and `%` don't count | Resource defense: bound the call stack, with the limit of a formula in a cell | The calculated field shows `#NAME?` | Not configurable |
| Query condition nesting | 48 levels of `and`, `or` and `not` | A saved workbook can hold it | A deeper condition fails with the diagnostic `definition`; a deeper one in Power Query stays text and is listed as unsupported | Not configurable |
| Power Query nesting | 144 levels and 1,048,576 tokens in one section | Resource defense: bound the call stack and the memory of an import | A query past the levels is kept as text and listed as unsupported; a section past the tokens isn't imported | Not configurable |
| `LAMBDA_LEVEL_LIMIT` | 2,048 evaluation levels across `LAMBDA` calls nested inside one another: 255 calls when the call stands alone, 226 when something is added to its result | Resource defense: keep recursion inside the host's stack. Excel allows 5,460 calls with one parameter. Each call counts the levels its body nests, so this is about half of what Chromium's stack holds for the deepest measured bodies; a family module's own stack is also checked before each call into it | A deeper call resolves to `#NUM!` | Not configurable |
| `RANGE_CELL_LIMIT` | 4,194,304 cells copied from ranges per formula, four whole columns at Excel's 1,048,576-row limit | Resource defense: bound the memory of functions that copy their range values, such as `MEDIAN`, `LARGE` or `TEXTJOIN` (Excel has no such limit). `SUM`, `COUNT`, `COUNTA`, `AVERAGE`, `MIN`, `MAX`, `COUNTIF(S)`, `SUMIF(S)`, `AVERAGEIF(S)`, `MAXIFS`, `MINIFS`, and `SUMPRODUCT` over ranges of values read the cells in place and have no limit | A formula that copies more range cells resolves to `#NUM!` | Not configurable |
| `SPILL_MAX_ROWS` / `SPILL_MAX_COLS` | 1,048,576 rows and 16,384 columns per matrix | Compatibility and resource defense: match worksheet axes before allocation | An invalid or oversized dimension resolves to `#NUM!` | Not configurable |
| `SPILL_MAX_CELLS` / `SPILL_MAX_BYTES` | 1,048,576 cells, one full column, and 64 MiB value/intermediate storage per matrix operation | Resource defense: bound dynamic arrays, criteria matrices, transforms, and spill materialization | Preflight or materialization resolves to `#NUM!`; no truncated matrix is installed | Not configurable |
| `SPILL_MAX_RECOMPUTE_CELLS` | 2,000,000 cell operations per dynamic operation, and 2,000,000 array cells per recalculation | Resource defense: bound filtering, sorting, transforms, grouping work, and the arrays one recalculation produces. `GROUPBY` and `PIVOTBY` count their groups, sorting, result cells and the rows they pass to an aggregate function other than `SUM` or `PERCENTOF`, not their source rows | The operation resolves to `#NUM!`; spill publication remains atomic. Each array formula counts its size against the recalculation's budget before it runs; a size read from a cell or reference counts what the formula produced. The formula that crosses the budget, and every later array formula in that recalculation, resolves to `#NUM!` | Not configurable |
| `GROUPING_MAX_PLACEMENTS` | 16,777,216 group placements per `GROUPBY` or `PIVOTBY`, counted once per value column | Resource defense: bound the row lists and sums of a grouping, which grow with the source rows times the levels. A source row counts once for the root and each row level, and for `PIVOTBY` also for the root and each column level and every pair of a row and a column level: 11 with two row fields and one column field | The function resolves to `#NUM!` | Not configurable |
| `MATRIX_WORK_LIMIT` | 2^30 multiply-adds per `MMULT`, `MINVERSE` or `MDETERM`: two 1,024 × 1,024 matrices | Resource defense: bound the cubic work of one matrix function. Excel computes larger matrices | A larger product, inverse or determinant resolves to `#NUM!` | Not configurable |
| `LET_BINDING_LIMIT` | 126 lexical bindings per `LET` | Resource defense: bound binding state and source expansion | Binding 127 resolves to `#VALUE!` | Not configurable |
| `LET_EXPANDED_NODE_LIMIT` | 16,384 reachable expanded AST nodes | Resource defense: bound lazy substitution, including repeated bindings | The first node above the ceiling resolves to `#NUM!`; unused bindings do not consume expansion work | Not configurable |
| `MAX_TEXT_OUTPUT_BYTES` | 16 MiB generated text | Resource defense: bound Unicode output and text substitution work | Excess work resolves to `#NUM!` | Not configurable |
| Financial root solver | `IRR`: 3 searches of 100 steps. `RATE`: 1 search of 200 steps. Both stop at a step and a value below `1e-7` | The same search as Excel's, so the same rate, and resource defense | Invalid domains or no rate found resolve to `#NUM!`, an overflow in `IRR` to `#DIV/0!` | Not configurable |

See [formula functions, exact semantics, errors, and compatibility](/docs/features/formulas/authoring-and-references/) and the [inventory-generated function reference](/docs/reference/formula-functions/).

### Errors that Excel does not have

One error value is Sheetwrite's own. Excel does not have it, so a workbook that shows it shows something else in Excel. A circular reference shows 0, as in Excel; [While iteration is off](/docs/features/formulas/iterative-calculation/#while-iteration-is-off) lists where Sheetwrite still differs.

| Error | Sheetwrite shows it when | Excel instead | In an XLSX export |
| --- | --- | --- | --- |
| `#GETTING_DATA` | A formula reads [datasource](/docs/features/data/datasources/) cells that have not loaded yet, or calls a function whose [engine family](/docs/start/engine-families/) has not loaded yet | Has no unloaded cells. Its nearest error, `#BUSY!`, marks a formula that waits for a slow resource, such as values from an external workbook link ([How to correct a #BUSY! error](https://support.microsoft.com/en-us/excel/how-to-correct-a-busy-error)) | The formula without a saved result, so Excel calculates it when it opens the file |

## Transactions and snapshots

[`DEFAULT_TRANSACTION_RESOURCE_LIMITS`](/docs/api/core/default-transaction-resource-limits/) owns the atomic mutation defaults. A transaction at the ceiling is accepted; exceeding either ceiling returns a `resource-limit` rejection and applies none of an atomic transaction.

| Owner / resource | Default and unit | Why / evidence class | Behavior above the ceiling | Supported override |
| --- | --- | --- | --- | --- |
| `maxOperations` | 10,000 `DocumentOp` objects per transaction | Resource defense: bound object-heavy validation and dispatch | Transaction is rejected | `GridOptions.transactionResourceLimits`, `SheetwriteStoreOptions.transactionResourceLimits`, or an explicit limit passed to `validateTransactionResources` |
| `maxEncodedBytes` | 8 MiB of UTF-8 JSON per operation array | Resource defense: bound exact payload inspection | Transaction is rejected | Same paths as `maxOperations` |

Transactions from your code keep these limits. Undo and redo first try a lossless `restoreBlock` operation when a packed restore exceeds the byte limit. A 1,000 × 1,000 number clear and a 300,000-cell text clear can fit one version without raising either 8 MiB limit.

`restoreBlock` carries base64 raw DEFLATE of UTF-8 JSON for a `PackedCellBlock`. Each block is limited to 64 MiB of decoded JSON and 4,000,000 cells. Validation checks the compressed stream, exact decoded size, cell dimensions, values, formulas, references, and styles before mutation. These expansion ceilings are fixed.

If compact encoding cannot fit, the Grid splits packed restores into smaller operations and applies them as one atomic batch. The batch keeps one undo step and one committed change event. Sync requires an adapter with `commitBatch`; each member version still passes the normal 8 MiB and operation limits. The whole batch has at most 16 versions and 64 MiB of encoded operations. A peer applies all members once or none. These larger internal ceilings are not available to your own `applyTransaction` calls.

If the restore exceeds the batch ceilings, cannot be split, or needs an unsupported adapter method, `grid.undo()` changes nothing and emits `mutation-rejected`. A fixed-limit rejection removes that entry so older edits remain undoable. Your server and other clients must support `restoreBlock` and batch metadata before exchanging these versions. Existing operation kinds, results and events do not change. XLSX export reads restored values from the document; it does not store the compressed operation.

[`DEFAULT_SNAPSHOT_RESOURCE_LIMITS`](/docs/api/core/default-snapshot-resource-limits/) owns the defaults of `validateWorkbookSnapshot()`. Opening a document with `createGrid(host, { snapshot })` or `SheetwriteStore.fromSnapshot()` applies `maxSheets`, `maxMetadataEntries`, `maxSerializedBytes` and `maxFilledCells` only when you set them, so whatever `exportSnapshot()` gave opens again as long as the memory has room for it. Set them to protect your app from documents of people you don't know. Exceeding one produces a path-qualified validation error or `SnapshotResourceError` before store allocation; an allocation failure within a configured ceiling still surfaces as a resource failure.

`maxFilledCells` counts the cells of the whole workbook that have content or a format of their own. Empty cells don't count, so a workbook can have many large sheets that are mostly empty. The limit holds for the user's own edits and for imported files. An edit that fills no more cells than before always works. An edit from another user is never refused for this limit, and neither is an undo, because every copy of the document has to stay the same. So a document can have more filled cells than this. It still opens, and the grid's `data-problem` event says so with the code `above-cell-limit`. Sheets with paged datasource storage don't count.

A sheet is never larger than Excel's: a `maxRowsPerSheet` above 1,048,576 or a `maxColumnsPerSheet` above 16,384 is refused when you set it, with an `invalid-limits` error. If your data has more rows, split it over several sheets, or connect a [paged data source](/docs/features/data/datasources/) and filter on the server, so that the rows a user asks for fit one sheet.

The store also holds row and column inserts to these limits, so a sheet never grows past what its own snapshot can load. A transaction whose `addRows` or `addColumns` would pass `maxRowsPerSheet` or `maxColumnsPerSheet` is rejected atomically with a `resource-limit` issue (`sheet-rows` or `sheet-columns`) that names the limit, and nothing changes. Insert Rows Above/Below and Insert Columns Left/Right in the grid show that message in the grid's alert and emit `mutation-rejected`. A sheet exactly at a limit still saves and loads.

| Owner / resource | Default and unit | Why / evidence class | Behavior above the ceiling | Supported override |
| --- | --- | --- | --- | --- |
| `maxSheets` | 256 sheets per workbook | Resource defense: bound sheet-indexed schema/store state | Snapshot or direct workbook construction is rejected | `SnapshotValidationOptions.resourceLimits`, `SheetwriteStoreOptions.snapshotResourceLimits`, or `snapshotResourceLimits` in `createGrid` |
| `maxRowsPerSheet` | 1,048,576 rows per sheet; fewer in a sheet with more than 4,095 columns, where rows times columns can be at most 4,294,967,295 | Compatibility: Excel's worksheet height, shared with XLSX | Rejected before allocation; a row insert past it is rejected with `sheet-rows` | Same snapshot resource-limit paths, to a lower number only |
| `maxColumnsPerSheet` | 16,384 columns per sheet | Compatibility: worksheet width shared with XLSX | Rejected before allocation; a column insert past it is rejected with `sheet-columns` | Same snapshot resource-limit paths, to a lower number only |
| `maxMetadataEntries` | 1,000,000 aggregate entries | Resource defense: bound names and sheet metadata collections | Rejected during resource preflight | Same snapshot resource-limit paths |
| `maxSerializedBytes` | 512 MiB of UTF-8 JSON | Resource defense: bound snapshot JSON-safety inspection. As much as Chrome and Node can hold in one text, about 7,000,000 numbers. The grid's File > Open writes no such text and has no such limit | Validation returns a resource-limit error | Same snapshot resource-limit paths |
| `maxFilledCells` | 25,000,000 cells with content or a format, in the whole workbook | Resource defense: full sheets take about 13 bytes a cell, so about 325 MB | An edit past it is rejected with `filled-cells` | Same snapshot resource-limit paths. A higher number only lets larger documents open; edits stay at the default |

See [persistence and recovery](/docs/features/data/persistence/) and [document operations](/docs/reference/document-operations/).

## CSV and TSV

[`CsvLimits`](/docs/api/core/csv-limits/) bounds what `openCsv` and `previewCsv` read. A larger file fails with the code `resource-limit`, and no part of it is imported. Export has no limits: it streams.

| Resource | Default and unit | Why / evidence class | Behavior at or above the boundary | Supported override |
| --- | --- | --- | --- | --- |
| `maxRows` | 1,048,576 rows | Compatibility: Excel's worksheet height | Row 1,048,577 fails, or is left out with `rowsPastLimit: "leaveOut"` | `limits.maxRows` |
| `maxColumns` | 16,384 fields in one row | Compatibility: Excel's worksheet width | Field 16,385 in one row fails | `limits.maxColumns` |
| `maxCells` | 20,000,000 cells, rows times columns | Resource defense: bound the cells of one file | A file that needs more fails | `limits.maxCells`; the workbook still holds at most the store's `maxFilledCells` |
| `maxFieldUtf8Bytes` | 1 MiB of UTF-8 per field | Resource defense: an unclosed quote must not take the whole file into one cell | One byte above the ceiling fails | `limits.maxFieldUtf8Bytes` |

A paste has fixed limits: 32 MB of text, 1,048,576 rows, 16,384 columns and 4,194,304 cells. See [CSV and TSV](/docs/import-export/csv-and-tsv/#limits-and-cancelling).

## Synchronization and presence

[`DEFAULT_SYNC_COORDINATOR_LIMITS`](/docs/api/core-sync/default-sync-coordinator-limits/) owns remote-input and durable-queue defaults. All fields accept positive safe-integer overrides through `SyncCoordinatorOptions.limits`.

| Resource | Default and unit | Why / evidence class | Behavior at or above the boundary | Supported override |
| --- | --- | --- | --- | --- |
| `maxMutationIdBytes` | 256 UTF-8 bytes per mutation ID | Resource defense: IDs cross transport and persistence boundaries | At the ceiling accepted; an oversized ID is a typed protocol error | `limits.maxMutationIdBytes` |
| `maxOperationsPerVersion` | 10,000 operations per remote version | Resource defense: match one atomic transaction | At the ceiling accepted; above it emits a protocol error and reload requirement | `limits.maxOperationsPerVersion` |
| `maxVersionPayloadBytes` | 8 MiB UTF-8 JSON per remote version | Resource defense: match one atomic transaction payload | At the ceiling accepted; above it emits a protocol error and reload requirement | `limits.maxVersionPayloadBytes` |
| `maxBatchVersions` | 16 versions per atomic batch | Resource defense: bound one all-or-nothing step | More versions are rejected before local or peer mutation | `limits.maxBatchVersions`; may only lower the fixed ceiling |
| `maxBatchBytes` | 64 MiB aggregate encoded operations per batch | Resource defense: bound assembled batch payload | Oversized batches are rejected without applying a member | `limits.maxBatchBytes`; may only lower the fixed ceiling |
| `maxFutureVersionDistance` | 1,024 versions ahead | Recovery bound: avoid retaining an unbounded gap | A greater distance clears the gap buffer and requests reload/recovery | `limits.maxFutureVersionDistance` |
| `maxBufferedVersions` | 256 future versions | Resource defense: bound retained gap count | The next version clears the gap buffer and requests reload/recovery | `limits.maxBufferedVersions` |
| `maxBufferedOperations` | 40,000 aggregate operations | Resource defense: bound retained gap work | The operation that would exceed it clears the gap buffer and requests reload/recovery | `limits.maxBufferedOperations` |
| `maxBufferedBytes` | 32 MiB aggregate UTF-8 JSON | Resource defense: bound retained gap payloads | The operation that would exceed it clears the gap buffer and requests reload/recovery | `limits.maxBufferedBytes` |
| `maxRecentAcknowledgements` | 4,096 mutation IDs | Resource defense: bound echo-deduplication state | The oldest ID expires; a later stale echo is a reload-requiring protocol violation | `limits.maxRecentAcknowledgements` |
| `maxPendingCommits` | 10,000 pending commits | Durability bound: cap retained offline work | At the ceiling capacity is `full`; another local transaction is rejected atomically | `limits.maxPendingCommits` |
| `maxPendingOperations` | 100,000 aggregate pending operations | Durability bound: cap retained offline work | At the ceiling capacity is `full`; a transaction that would exceed it is rejected | `limits.maxPendingOperations` |
| `maxPendingEncodedBytes` | 128 MiB aggregate UTF-8 JSON | Durability bound: cap retained offline payloads | At the ceiling capacity is `full`; a transaction that would exceed it is rejected | `limits.maxPendingEncodedBytes` |

`PresenceCoordinator` owns its independent ephemeral defaults:

| Resource | Default and unit | Why / evidence class | Behavior at the boundary | Supported override |
| --- | --- | --- | --- | --- |
| `heartbeatMs` | 15,000 ms (15 s) | Interaction tuning: periodic publish and stale pruning | Timer publishes/prunes each interval | `PresenceCoordinatorOptions.heartbeatMs`; `0` disables the timer |
| `timeoutMs` | 45,000 ms (45 s) | Interaction tuning: three default heartbeat intervals of silence | An actor at or beyond the idle cutoff is expired | `PresenceCoordinatorOptions.timeoutMs` |
| `maxActors` | 32 remote actors | Resource defense: bound overlay state | Receiving a new actor at capacity evicts the oldest actor | `PresenceCoordinatorOptions.maxActors` (minimum 1) |
| `maxRangesPerActor` | 8 selection ranges | Resource defense: bound payload and overlay work | Additional outbound/inbound ranges are truncated | `PresenceCoordinatorOptions.maxRangesPerActor` (minimum 1) |

See [durable commits, version gaps, and presence](/docs/features/collaboration/).

## XLSX codec

[`DEFAULT_XLSX_RESOURCE_LIMITS`](/docs/api/core/default-xlsx-resource-limits/) owns every optional codec path. Each ceiling is inclusive; exceeding one throws `XlsxResourceError` and returns no partial workbook, except `maxPreservedBytes`, which drops kept parts instead. Override `maxCells` through `XlsxWorkbookOptions.maxCells`; override every other field through `XlsxWorkbookOptions.resourceLimits`.

| Resource | Default and unit | Why / evidence class | Behavior above the ceiling | Supported override |
| --- | --- | --- | --- | --- |
| `maxInputBytes` | 32 MiB compressed input | Resource defense: bound caller input | Import throws before ZIP parsing | `resourceLimits.maxInputBytes` |
| `maxOutputBytes` | 128 MiB encoded output | Resource defense: bound the returned byte array | Export throws during preflight or after encoding | `resourceLimits.maxOutputBytes` |
| `maxArchiveEntries` | 1,024 ZIP entries | Resource defense: bound archive fan-out | Import/export throws | `resourceLimits.maxArchiveEntries` |
| `maxEntryUncompressedBytes` | 256 MiB per ZIP entry | Resource defense: bound one inflated/encoded part; a worksheet of `maxCells` numbers is about 170 MiB | Import/export throws | `resourceLimits.maxEntryUncompressedBytes` |
| `maxTotalUncompressedBytes` | 512 MiB aggregate ZIP content | Resource defense: bound total inflated/encoded parts | Import/export throws | `resourceLimits.maxTotalUncompressedBytes` |
| `maxCompressionRatio` | 100:1 uncompressed/compressed | Resource defense: reject zip-bomb-like entries | Import throws | `resourceLimits.maxCompressionRatio` |
| `maxPreservedBytes` | 64 MiB of compressed kept parts | Resource defense: bound the unmodelled parts a workbook keeps for its next save | The part graph that would pass it is dropped with an `unsupported-feature` warning; import and export go on | `resourceLimits.maxPreservedBytes` |
| `maxSheets` | 256 worksheets | Resource defense: bound workbook collections | Import/export throws | `resourceLimits.maxSheets` |
| `maxRowsPerSheet` | 1,048,576 rows per worksheet | Compatibility: SpreadsheetML worksheet height | Import/export throws | `resourceLimits.maxRowsPerSheet`, to a lower number only |
| `maxColumnsPerSheet` | 16,384 columns per worksheet | Compatibility: SpreadsheetML worksheet width | Import/export throws | `resourceLimits.maxColumnsPerSheet`, to a lower number only |
| `maxCells` | 25,000,000 cells with content or a format, as many as a workbook's edits may fill | Resource defense: bound conversion work and memory | Import/export throws | Top-level `XlsxWorkbookOptions.maxCells` |
| `maxMerges` | 100,000 aggregate merged ranges | Resource defense: bound merge collections | Import/export throws | `resourceLimits.maxMerges` |
| `maxStyles` | 65,536 style-related records | Resource defense: bound style tables | Import/export throws | `resourceLimits.maxStyles` |
| `maxXmlElements` | 2,000,000 elements per XML part | Resource defense: bound parser nodes; the cells of a worksheet aren't counted here, `maxCells` bounds them | Import throws | `resourceLimits.maxXmlElements` |
| `maxXmlDepth` | 64 nested elements per XML part | Resource defense: bound parser nesting | Import throws | `resourceLimits.maxXmlDepth` |
| `maxXmlAttributesPerElement` | 128 attributes per element | Resource defense: bound per-node parsing | Import throws | `resourceLimits.maxXmlAttributesPerElement` |
| `maxXmlTextBytes` | 16 MiB UTF-8 text per element or attribute | Resource defense: bound XML text accumulation, except for the texts of cells on import | Import/export throws | `resourceLimits.maxXmlTextBytes` |

Table and workbook conversions account cells according to the active path (for example, table export accounts its rectangular table). Raising dimensions does not add fidelity for unsupported workbook features. A worksheet of up to 1,048,576 rows, Excel's limit, imports and loads in a store or grid. See [XLSX compatibility](/docs/import-export/xlsx-export/#workbook-interchange).

## Related guides

- [Supported formulas and formula errors](/docs/features/formulas/authoring-and-references/#supported-formulas)
- [Datasource pages and allocation-lazy storage](/docs/features/data/datasources/#requests-and-pages)
- [Data operations and export](/docs/features/data/data-operations/)
- [Accessibility limits](/docs/features/accessibility/)
- [Persistence and recovery](/docs/features/data/persistence/)
- [Collaboration and presence](/docs/features/collaboration/)
- [Worker fallback](/docs/features/worker-rendering/)
