---
title: Calculation engine
description: Understand engine builds, incremental recalculation, spills, paged data, formula errors, volatility, and iteration.
updated: "0.7.0"
---

Sheetwrite calculates formulas in a Rust engine compiled to WebAssembly. The
TypeScript core sends edits to the engine as transactions, and the engine keeps
every formula result current. This page explains the model. The
[formulas guide](/docs/features/formulas/authoring-and-references/) has the exact syntax and semantics.

## One engine, two builds

| Build | Package | Use it when |
| --- | --- | --- |
| Default | `@sheetwrite/wasm` | The app needs the standard functions: math, lookup, text, logic, dates, dynamic arrays, and `LET`. It is the smallest download. |
| Full | `@sheetwrite/formulas` | The app needs analysis functions: `GROUPBY`, `PIVOTBY`, `LAMBDA`, statistics, regression, finance, regex, and more. |

Both builds compile from the same source and have the same API, storage, and
limits. The full build only registers more functions.
An app selects one build once, before it creates a Grid or a store, and cannot
change it later. See [Choose an engine](/docs/start/choose-an-engine/) and the
[analysis formulas guide](/docs/features/formulas/analysis-formulas/).

## What happens on an edit

1. The Grid or the host submits a transaction, for example a `set` operation.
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
circular reference and shows `#CYCLE!`. When the workbook turns on
[iterative calculation](/docs/features/formulas/iterative-calculation/), the engine
calculates each cycle until every value changes by at most the configured tolerance
or the iteration limit is reached. A cycle that does not converge keeps its last
values. Iteration defaults to off, with 100 iterations and a maximum change of
0.001. Multi-cell spilling formulas inside a cycle still show `#CYCLE!`.

## Spills

A formula that returns an array, such as `=SORT(A2:A100)` or `={1,2;3,4}`,
**spills**: the formula cell is the anchor, and the result fills the cells to
its right and below. Spills are atomic. If any destination cell is not empty,
the anchor shows `#SPILL!` and no partial result appears.

`A1#` refers to the current spill of `A1` and follows it when it grows or
shrinks. When one spill reads another, the engine calculates them in dependency
order, so the reader always sees current values. Spills that read each other
show `#CYCLE!`. See [Dynamic arrays and spills](/docs/features/formulas/dynamic-arrays-and-spills/#dynamic-arrays-and-spills).

## Paged data and `#LOADING!`

With a windowed datasource, only some rows are in memory. A formula that reads
cells that are not loaded yet has the value `#LOADING!` and calculates again
when they arrive. On screen the grid paints a grey placeholder bar instead of
the text, while `getCell` returns `#LOADING!` (see
[Cells that have not loaded](/docs/frameworks/lifecycle/#cells-that-have-not-loaded)).
For visible formulas, the Grid asks the engine which same-sheet cells
they read and loads those cells with the window, within a cell budget. `INDEX`
that returns one cell waits only for that cell, not for the rest of its area. See
[Cells that visible formulas read](/docs/features/data/datasources/#cells-that-visible-formulas-read).

## Errors are values

A formula error is a result, not an exception: `#DIV/0!`, `#N/A`, `#NAME?`,
`#NULL!`, `#REF!`, `#VALUE!`, `#NUM!`, `#SPILL!`, `#CALC!`, `#CYCLE!`, and `#LOADING!`.
Errors flow to dependent formulas, and `IFERROR` can replace them. An unknown
function returns `#NAME?`, and its source stays in the document, so a later
engine build can calculate it. See [Scalars, coercion, and errors](/docs/features/formulas/authoring-and-references/#scalars-coercion-and-errors).

## Limits

Every formula runs inside fixed resource limits. When a formula reaches a limit,
it returns an error, usually `#NUM!`, and never a partial result:

- a function that copies its range values, such as `MEDIAN`, can copy at most
  4,194,304 cells, four whole columns at Excel's 1,048,576-row limit. `SUM`,
  `COUNT`, `COUNTIF`, `SUMIFS` and the other aggregates read cells in place
  and, as in Excel, have no range limit;
- one spill can hold at most 1,000,000 cells and 64 MiB;
- one dynamic-array calculation can do at most 2,000,000 cell operations;
- dependencies and nested expressions can be at most 256 levels deep.

The [compatibility limits](/docs/reference/compatibility-limits/#formula-evaluation)
list every limit, its unit, and its behavior.

## No network, no code from the document

Formula calculation makes no network request and runs no JavaScript from the
document. It runs only the JavaScript functions that the host installs with
`functionsAddon`; see [Custom functions](/docs/features/formulas/custom-functions/).
Functions that need external data, such as `WEBSERVICE` or
`GOOGLEFINANCE`, are not supported. `TODAY` and `NOW` read the clock once per
recalculation, so every formula in one recalculation sees the same time.

## Volatile functions

`OFFSET`, `INDIRECT`, `RAND`, `RANDBETWEEN`, `TODAY`, `NOW`, `SHEET`, `SHEETS` and `INFO` are volatile.
Each transaction that changes cell inputs recalculates them and their dependents,
as in Excel. A transaction without cell changes recalculates nothing. Other
formulas recalculate only when a cell they read changes. Workbooks without
volatile formulas do no extra work; the cost grows with the volatile formulas
and their dependents, not the workbook size.
See [Volatile functions](/docs/features/formulas/volatile-functions/).

`OFFSET` and `INDIRECT` choose references during calculation rather than relying
only on references visible in the formula source. Their results can feed
reference-taking functions or spill multiple cells. Volatile recalculation keeps
their runtime-selected targets current; a runtime dependency cycle returns
`#CYCLE!` when iteration is off. See
[OFFSET and INDIRECT](/docs/features/formulas/offset-and-indirect/)
for notation, bounds, and reference-text rewrite rules.
