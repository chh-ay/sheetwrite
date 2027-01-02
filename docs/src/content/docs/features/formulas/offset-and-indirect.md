---
title: OFFSET and INDIRECT
description: Choose the cells a formula reads at calculation time with OFFSET and INDIRECT, which errors they return, and why they recalculate after every edit.
order: 40
icon: arrow-right
---

`OFFSET` and `INDIRECT` pick the cells a formula reads while it calculates, from numbers or text, instead of a fixed reference. This example sums the three cells one column right of A1:

```ts prelude="core" partial="requires an initialized grid with the inputs shown below" title="Sum a shifted reference"
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 2 },
      value: { kind: "formula", src: "=SUM(OFFSET(A1,0,1,3,1))" } },
  ],
});
```

<div class="sw-grid-result" data-caption="Result: OFFSET selects B1:B3 and C1 sums them.">

| 1 | 10 | **60** |
| --- | --- | --- |
| 2 | 20 | |
| 3 | 30 | |

</div>

[Try it live — formula showcase](/showcases/formulas/). Edit a formula to try this example.

<details>
<summary>Full setup</summary>

```ts compile title="Sum a shifted reference in a grid"
import { createGrid } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const grid = await createGrid(host, {
  workbook: {
    activeSheet: "sheet1",
    sheets: [{
      id: "sheet1", name: "Sheet1", rowCount: 3,
      columns: [
        { key: "a", header: "A", width: 120 },
        { key: "b", header: "B", width: 120 },
        { key: "result", header: "Result", width: 120 },
      ],
    }],
  },
  data: { rowCount: 3, columns: { a: [1, 2, 3], b: [10, 20, 30], result: [null, null, null] } },
});

grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 2 },
      value: { kind: "formula", src: "=SUM(OFFSET(A1,0,1,3,1))" } },
  ],
});
```

</details>

## Dynamic references

`OFFSET(reference, rows, cols, [height], [width])` returns a reference shifted from the top-left cell of `reference`. Omitted dimensions inherit the original reference's height and width. For example, `=SUM(OFFSET(A1,0,1,3,1))` sums `B1:B3`; `=OFFSET(A1:A3,0,1)` spills those three cells. Offsets truncate toward zero. A result outside the Excel grid returns `#REF!`. Height and width must be positive; nonpositive dimensions, a non-reference first argument or a nonnumeric offset return `#VALUE!`.

`INDIRECT(text, [a1])` resolves reference text at calculation time. The default `a1=TRUE` accepts A1 notation, such as `=INDIRECT("B"&A1)`. With `FALSE`, it accepts R1C1 notation: `=INDIRECT("R1C2",FALSE)` reads `B1`, and `=INDIRECT("R[-1]C",FALSE)` reads the cell one row above the formula. Sheet-qualified references, defined names and table references are supported. Invalid text, missing targets and external workbook references return `#REF!`; evaluation never opens another workbook.

Both functions return references, so they can feed reference-taking functions such as `ROW`, `AREAS`, `SUM` and `FORMULATEXT`; multi-cell formula results spill. A dependency cycle that appears only while they calculate shows 0, as in Excel, unless [iterative calculation](/docs/features/formulas/iterative-calculation/) is on. Existing range and spill limits apply, and reading beyond the loaded sheet returns `#REF!`.

### Several places at once

An array as an offset or as the text gives a list of references, one for each element, as in Excel. `TAKE`, `DROP` and `TRIMRANGE` with an array of counts do the same. What a function makes of the list depends on what it takes:

| With 4, 6, 4 and 8 in `A1:A4` | Result | Why |
| --- | --- | --- |
| `=SUBTOTAL(9,OFFSET(A1,{0;1;2},0))` | 4, 6, 4 | A function that takes a reference, such as `SUBTOTAL`, `COUNTIF`, `ROW` or `N`, runs once for each |
| `=SUM(OFFSET(A1,{0;1},0,2,1))` | 10 | `SUM` and other functions that add up read the first cell of each: `A1` and `A2` |
| `=OFFSET(A1,{0;1},0)` | `#VALUE!`, `#VALUE!` | A cell, a calculation and most other functions can't use a reference inside an array |

To add up all cells of each reference, use `=SUM(SUBTOTAL(9,OFFSET(A1,{0;1},0,2,1)))`.

Fill, copy and structural edits rewrite ordinary reference arguments to `OFFSET`. They do not rewrite text inside `INDIRECT`: `"A1"` remains `"A1"` after a row insertion.


## Runtime recalculation

Runtime targets are not added to the static dependency graph, so these functions are volatile: they recalculate after each edit, even when the target is chosen at runtime. A sheet recompute with volatile formulas recalculates volatile formulas across the workbook. An unchanged spill does not recalculate its readers.

A one-cell result is a plain scalar, not a one-cell spill, and uses no spill budget. Merged runtime reads do not create a false cycle.

See [volatile functions](/docs/features/formulas/volatile-functions/) for explicit recalculation and [dynamic arrays and spills](/docs/features/formulas/dynamic-arrays-and-spills/) for limits.
