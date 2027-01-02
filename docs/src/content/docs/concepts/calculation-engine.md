---
title: Calculation engine
description: "How Sheetwrite's formula engine works: what loads when, what recalculates after an edit, spills, data still loading, errors, volatile functions and iteration."
order: 20
icon: engine
updated: "0.8.0"
---

Sheetwrite calculates formulas in a Rust engine compiled to WebAssembly. The
TypeScript core sends edits to the engine as transactions, and the engine keeps
every formula result current. This page explains the model. The
[formulas guide](/docs/features/formulas/authoring-and-references/) has the exact syntax and semantics.

## One engine, loaded in parts

`@sheetwrite/wasm` is the one engine, and `@sheetwrite/core` installs it. Its
primary module holds storage, recalculation, and the standard math, lookup,
text, logic, date and dynamic array functions. Statistics, finance, `LAMBDA`,
`GROUPBY` and `PIVOTBY`, pivot tables, the data model and the other areas are
families that load the first time a formula needs them; until a family
arrives, the formula shows `#GETTING_DATA` (see [below](#paged-data-and-values-still-loading)).
Node loads every family with the engine. See
[Formulas that load on demand](/docs/start/engine-families/) and the
[analysis formulas guide](/docs/features/formulas/analysis-formulas/).

## What happens on an edit

1. The grid or your code applies a transaction, for example a `set` operation.
2. The engine stores the new values and marks the changed cells dirty.
3. A dependency index records which formulas read which cells and ranges. The
   engine uses it to find every formula that the dirty cells affect, also
   through other formulas.
4. Only those formulas calculate again. A formula that no change reaches keeps
   its result.
5. The transaction returns after the calculation. `store.getCell(address).resolved`
   gives the new result at once, and the `change` event and the next paint show it.

The dependency index changes only when formula reads change. If you rewrite a
formula and its cell and range reads stay the same, for example a new constant,
the index stays valid.

A formula that reads its own result, directly or through other formulas, is a
circular reference and shows 0, as in Excel, and so does every formula that
reads it. When the workbook turns on
[iterative calculation](/docs/features/formulas/iterative-calculation/), the engine
calculates each cycle until every value changes by at most the configured tolerance
or the iteration limit is reached. A cycle that does not converge keeps its last
values. Iteration defaults to off, with 100 iterations and a maximum change of
0.001. Multi-cell spilling formulas inside a cycle still show 0. See
[While iteration is off](/docs/features/formulas/iterative-calculation/#while-iteration-is-off).

### Reading a range

`SheetwriteStore#cellValues(range)` gives the result of every cell in a range,
row by row, as `{ row, col, value }`. It reads 4,096 rows from the engine at a
time as you iterate, so the iterator helpers stop reading once they have what
they need. On a million rows, finding the first 100 values over a threshold
takes about a quarter of the time of a `getCell` loop, and reading the first
100 rows does not read the rest. An edit made while you iterate shows in the
rows read after it. Like any iterator, the result can be read once; call
`cellValues` again to read the range again. To copy a whole range into arrays,
`getDataWindow` is faster.

```ts compile title="Find the first large amounts"
import { initSheetwrite, SheetwriteStore } from "@sheetwrite/core";

await initSheetwrite();
const store = new SheetwriteStore(
  {
    activeSheet: "sales",
    sheets: [{ id: "sales", name: "Sales", rowCount: 4, columns: [
      { key: "amount", header: "Amount", width: 100 },
    ] }],
  },
  { rowCount: 4, columns: { amount: [120, 4_800, 75, 9_100] } },
);

const large = store
  .cellValues({ sheet: "sales", start: { row: 0, col: 0 }, end: { row: 3, col: 0 } })
  .filter((cell) => typeof cell.value === "number" && cell.value > 1_000)
  .take(10)
  .map((cell) => cell.row)
  .toArray();
console.log(large); // [1, 3]
store.dispose();
```

## Spills

A formula that returns an array, such as `=SORT(A2:A100)` or `={1,2;3,4}`,
**spills**: the formula cell is the anchor, and the result fills the cells to
its right and below. Spills are atomic. If any destination cell is not empty,
the anchor shows `#SPILL!` and no partial result appears.

`A1#` refers to the current spill of `A1` and follows it when it grows or
shrinks. When one spill reads another, the engine calculates them in dependency
order, so the reader always sees current values. Spills that read each other
are a circular reference and show 0. When another formula closes the loop, that
formula shows 0 and the spill keeps its values, as in Excel. So does a spill that
`OFFSET` or `INDIRECT` leads to its own cells: it reads them as empty. See [Dynamic arrays and spills](/docs/features/formulas/dynamic-arrays-and-spills/#dynamic-arrays-and-spills).

Avoid spills that determine each other's size. Two people can then see different
numbers for the same sheet, and nothing tells them, because both results fit the
formulas. Opening the document again shows everybody the same. Excel shows
different results too, depending on the order of typing, and keeps them. An
example is `=SEQUENCE(1+COUNTBLANK(L2))` in D1 with
`=SEQUENCE(1+MAX(0,MIN(A3,5-COUNT(H4:H18))))` in L1 and
`=SEQUENCE(IF(D2="",1,15))` in H1.

## Paged data and values still loading

With a windowed datasource, only some rows are in memory. A formula that reads
cells that are not loaded yet has the value `#GETTING_DATA` and calculates again
when they arrive. On screen the grid paints a grey placeholder bar instead of
the text, while `getCell` returns `#GETTING_DATA` (see
[Cells that have not loaded](/docs/frameworks/lifecycle/#cells-that-have-not-loaded)).
A `#GETTING_DATA` typed into a cell waits for nothing, so it shows its text, as
in Excel, or a run of `#` when the column is too narrow.
For visible formulas, the Grid asks the engine which same-sheet cells
they read and loads those cells with the window, within a cell budget. `INDEX`
that returns one cell waits only for that cell, not for the rest of its area. See
[Cells that visible formulas read](/docs/features/data/datasources/#cells-that-visible-formulas-read).

A formula that calls a function of an [engine family](/docs/start/engine-families/)
that has not loaded yet shows `#GETTING_DATA` the same way. The family starts
loading after the commit that entered the formula, or when the workbook loads,
and the formula calculates again when it arrives.

## Errors are values

A formula error is a result, not an exception: `#DIV/0!`, `#N/A`, `#NAME?`,
`#NULL!`, `#REF!`, `#VALUE!`, `#NUM!`, `#SPILL!`, `#CALC!`, and `#GETTING_DATA`.
Errors flow to dependent formulas, and `IFERROR` can replace them. An unknown
function returns `#NAME?`, and its source stays in the document, so a later
engine version can calculate it. See [Values, type conversion and errors](/docs/features/formulas/authoring-and-references/#values-type-conversion-and-errors).

## Limits

Every formula runs inside fixed resource limits. When a formula reaches a limit,
it returns an error, usually `#NUM!`, and never a partial result:

- a function that copies its range values, such as `MEDIAN`, can copy at most
  4,194,304 cells, four whole columns at Excel's 1,048,576-row limit. `SUM`,
  `COUNT`, `COUNTIF`, `SUMIFS` and the other aggregates read cells in place
  and, as in Excel, have no range limit;
- one spill can hold at most 1,048,576 cells, one full column, and 64 MiB;
- one dynamic-array calculation can do at most 2,000,000 cell operations;
- nested expressions can be at most 256 levels deep, and so can defined names
  that use one another. A chain of formulas, such as a running balance, can be
  as long as the sheet.

The [compatibility limits](/docs/reference/compatibility-limits/#formula-evaluation)
list every limit, its unit, and its behavior.

## No network, no code from the document

Formula calculation reads no data over the network and runs no JavaScript from
the document; the only file a formula can make the page fetch is one of the
engine's own [families](/docs/start/engine-families/). It runs only the
JavaScript functions that you install with
`functionsAddon`; see [Custom functions](/docs/features/formulas/custom-functions/).
Functions that need external data, such as `WEBSERVICE` or
`GOOGLEFINANCE`, are not supported. `TODAY` and `NOW` read the clock once per
recalculation, so every formula in one recalculation sees the same time.

## Volatile functions

`OFFSET`, `INDIRECT`, `RAND`, `RANDBETWEEN`, `RANDARRAY`, `TODAY`, `NOW`, `SHEET`, `SHEETS` and `INFO` are volatile.
Each transaction that changes cell inputs recalculates them and their dependents,
as in Excel. A transaction without cell changes recalculates nothing. Other
formulas recalculate only when a cell they read changes. Workbooks without
volatile formulas do no extra work; the cost grows with the volatile formulas
and their dependents, not the workbook size.
See [Volatile functions](/docs/features/formulas/volatile-functions/).

`OFFSET` and `INDIRECT` choose references during calculation rather than relying
only on references visible in the formula source. Their results can feed
reference-taking functions or spill multiple cells. Volatile recalculation keeps
their runtime-selected targets current; a runtime dependency cycle shows 0
when iteration is off. See
[OFFSET and INDIRECT](/docs/features/formulas/offset-and-indirect/)
for notation, bounds, and reference-text rewrite rules.
