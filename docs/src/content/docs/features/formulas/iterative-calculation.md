---
title: Iterative calculation
description: "Calculate circular references as Excel does: turn on iterative calculation, set the iteration limit and maximum change, and save it in XLSX files."
---

Enable iterative calculation to let a circular formula run until its value settles.

```ts prelude="core" partial="requires an initialized grid with the inputs shown below" title="Settle a circular counter"
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 },
      value: { kind: "formula", src: "=MIN(A1+1,3)" } },
  ],
});
grid.applyTransaction({
  patches: [{ op: "setCalculation",
    calculation: { iterate: true, maxIterations: 100, maxChange: 0.001 } }],
});
```

<div class="sw-grid-result" data-caption="Result: A1 settles at 3 with iterative calculation enabled">

| **3** |
| --- |

</div>

[Try it live — formula showcase](/showcases/formulas/). Edit a formula to try this example.

<details>
<summary>Full setup</summary>

```ts compile title="Settle a circular counter in a grid"
import { createGrid, initSheetwrite } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

await initSheetwrite();
const grid = createGrid(host, {
  workbook: {
    activeSheet: "sheet1",
    sheets: [{
      id: "sheet1", name: "Sheet1", rowCount: 1,
      columns: [
        { key: "result", header: "Result", type: "number", width: 120 },
      ],
    }],
  },
  data: { rowCount: 1, columns: { result: [null] } },
});

grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 },
      value: { kind: "formula", src: "=MIN(A1+1,3)" } },
  ],
});
grid.applyTransaction({
  patches: [{ op: "setCalculation",
    calculation: { iterate: true, maxIterations: 100, maxChange: 0.001 } }],
});
```

</details>

A circular reference is a formula that reads its own result, directly or
through other formulas. Iteration is off by default, as in Excel, and a
circular reference then shows 0. Turn on iterative calculation to calculate
the cycle again and again until its values settle.

## While iteration is off

As in Excel, a formula on a loop shows 0, with no error, and so does every
formula that reads a loop, directly or through other formulas, also one
entered later: with `A1` = `=A1+1`, `=LEN(A1)` and `=ISNUMBER(A1)` show 0.
An edit that breaks the loop calculates every one of them again.

- The first edit that closes a loop opens a warning, once per grid, as
  Excel's does. The grid's `circular-reference` event reports every edit
  that closes a new loop, with the cell Excel's status bar names.
- The spreadsheet shell's status bar shows "Circular References: A1", as
  Excel's does: the loop cell entered last, kept while its loop lasts. On
  another sheet it shows "Circular References".
- `store.circularReferences()` returns each loop's cells, sheet by sheet, in
  row-major order; `grid.getCircularReference()` returns the cell the status
  bar names.
- An XLSX file keeps the values Excel saved for a loop and the formulas that
  read it, as Excel shows them when it opens the file. A recalculation that
  no edit starts, such as a clock tick or turning iteration off, keeps them
  too, until an edit reaches the loop.

Excel calculates nothing on a loop after it closes: the cells of a loop and
the formulas that read it keep the values they showed before, and only the
cell just entered, or a formula entered later, shows 0. Sheetwrite shows 0
in all of them after an edit. A loop that only `OFFSET` or `INDIRECT` closes
shows 0, but the formulas that read it in the same recalculation calculate
from that 0, and `store.circularReferences()` does not list it.

A loop can also run through the cells of a spill: `A1` = `=SEQUENCE(3)+B1`
and `B1` = `=A2`. As in Excel, the spill keeps its values and one formula of
the loop shows 0, here `B1`; the others calculate from that 0. Sheetwrite
always picks the last formula that doesn't spill, in row order. Excel picks by
the order in which you entered them.

## Turn it on

Iterative calculation is a workbook setting. Commit it as a document operation:

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
store.applyTransaction({
  patches: [
    {
      op: "setCalculation",
      calculation: { iterate: true, maxIterations: 100, maxChange: 0.001 },
    },
  ],
});
```

| Field           | Default | Range                    | Meaning                                                             |
| --------------- | ------- | ------------------------ | ------------------------------------------------------------------- |
| `iterate`       | `false` | `true` or `false`        | Calculate circular references. When `false`, they show 0.           |
| `maxIterations` | `100`   | An integer, 1 to 32,767  | The maximum number of passes over one circular reference.           |
| `maxChange`     | `0.001` | A finite number, 0 or more | Stop when no value in the cycle changes by more than this amount. |

The defaults are the Excel defaults. The operation is undoable and goes through
collaboration like other document operations. A change of the setting
recalculates every formula. Values outside the ranges are rejected.

## How a cycle calculates

Each recalculation starts from the values that the cells show now, 0 for a
circular reference iteration left off. The engine then calculates the cells of
the cycle in row order. Each cell reads the newest values of the other cells. The
engine stops after `maxIterations` passes, or after the first pass in which
no value changes by more than `maxChange`.

- A cycle that does not settle keeps the values of its last pass. It does not
  show an error. Excel does the same.
- Formulas that read a cycle calculate once, after the cycle settles.
- Only numbers have a distance. A text or error value that changes keeps the
  calculation going until `maxIterations`.
- `OFFSET`, `INDIRECT`, and volatile functions such as `NOW` work inside a
  cycle. Runtime references can add members to a cycle as it calculates.
  Downstream readers wait until the cycle settles.

## Examples

A running total. Each recalculation adds `maxIterations` times `B1` to the
value that `A1` shows:

```formula partial="formula examples" title="Running total"
A1: =A1+B1
```

Interest on a balance that includes the interest. With `A1` = 1000 and
`B1` = 0.1, `C1` settles at 1000 × 0.1 / (1 − 0.1) ≈ 111.11:

```formula partial="formula examples" title="Interest on the balance"
C1: =B1*(A1+C1)
```

Newton's method for the square root of 2. Each pass moves `A1` closer to
1.41421356:

```formula partial="formula examples" title="Square root of 2"
A1: =IF(A1=0,1,A1-(A1^2-2)/(2*A1))
```

## Snapshots and XLSX files

The setting is in `snapshot.workbook.calculation`. Workbooks with the default
setting have no `calculation` field, so their snapshots do not change.

XLSX import reads `<calcPr iterate="1" iterateCount="100" iterateDelta="0.001"/>`
in `workbook.xml`. XLSX export writes the same attributes when the setting is
not the default.

## Limits

- A loop through the cells of a spill iterates. When the loop reads the cell
  that holds the spilling formula itself, that formula shows 0 and doesn't
  spill, as with iteration off.
- Excel calculates all of a workbook's circular references together, until
  every one of them settles or `maxIterations` passes are done, and again at
  every recalculation. Sheetwrite calculates each one on its own, when an
  edit reaches it. With `A1` = `=A1+1` and `B1` = `=(B1+10)/2`, Excel shows
  10 in `B1` and adds 100 to `A1` at every recalculation; Sheetwrite shows
  9.99939 in `B1` and adds 100 to `A1` only when an edit reaches it.
- The engine finds the circular references once per recalculation. Workbooks
  without circular references do no extra work. Memory for one recalculation
  grows with the number of formulas in its cycles, not with the number of
  iterations.
- Volatile functions such as `RAND` inside a cycle draw new values on each
  iteration. Such a cycle can reach `maxIterations` without settling.
