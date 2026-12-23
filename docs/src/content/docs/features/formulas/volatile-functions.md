---
title: Volatile functions
description: Functions such as RAND, NOW and OFFSET recalculate after every edit. See which ones do, and how to calculate with a fixed time.
order: 50
icon: refresh
---

A volatile function, such as `RAND` or `NOW`, recalculates after every edit, not only when its inputs change. This example shows the current time from a fixed clock:

```ts prelude="core" partial="requires an initialized grid with the inputs shown below" title="Read a fixed clock"
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 },
      value: { kind: "formula", src: "=TEXT(NOW(),\"yyyy-mm-dd hh:mm\")" } },
  ],
});
grid.store.recalculateVolatile(new Date(2026, 6, 13, 18));
```

<div class="sw-grid-result" data-caption="Result: A1 uses the fixed time">

| **2026-07-13 18:00** |
| --- |

</div>

[Try it live — formula showcase](/showcases/formulas/). Edit a formula to try this example.

<details>
<summary>Full setup</summary>

```ts compile title="Read a fixed clock in a grid"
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
      value: { kind: "formula", src: "=TEXT(NOW(),\"yyyy-mm-dd hh:mm\")" } },
  ],
});
grid.store.recalculateVolatile(new Date(2026, 6, 13, 18));
```

</details>

## Recalculation and clock

`OFFSET`, `INDIRECT`, `RAND`, `RANDBETWEEN`, `RANDARRAY`, `TODAY`, `NOW`, `SHEET`, `SHEETS` and `INFO` are volatile, and so is a [custom function](/docs/features/formulas/custom-functions/) with `volatile: true`. Each edit recalculates them and their dependents, as in Excel. A transaction without source changes recalculates nothing. `TODAY` and `NOW` read the clock once per recalculation, never during paint or a dependency read, so every formula in one recalculation sees the same time. To recalculate without an edit, or to use a fixed time, call `store.recalculateVolatile(date)` with that time:

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
store.recalculateVolatile(new Date(2026, 6, 13, 18));
```

The default uses `new Date()`. As in Excel, `TODAY` and `NOW` show the user's local time, daylight saving time included. A fixed instant such as `new Date("2026-07-13T18:00:00Z")` therefore shows another hour in another time zone. For the same result everywhere, for example in a test, pass a local time: `new Date(2026, 6, 13, 18)`. The next edit reads the clock again. `TODAY` returns its whole-day component; `NOW` retains the fraction.

`RAND()` returns a number in `[0, 1)`. `RANDBETWEEN(bottom, top)` returns an integer in `[bottom, top]`. It rounds `bottom` up and `top` down; if the result is an empty interval, it returns `#NUM!`, and a non-numeric bound returns `#VALUE!`. `RANDARRAY(rows, columns, min, max, whole_number)` spills `rows` by `columns` numbers from the same generator, from `min` up to `max`, or whole numbers from `min` to `max` when `whole_number` is TRUE; the counts default to 1 and the bounds to 0 and 1. A count below 1 is `#CALC!`, a negative count, more than 1,048,576 rows, `min` above `max` or a fraction as a bound of whole numbers is `#VALUE!`, and more than 16,384 columns is `#SPILL!`. A name that `LET` binds to `RANDARRAY` keeps one draw for each recalculation, as in Excel. Each engine instance seeds its own generator. The generator is not cryptographic.

## Work and limits

The engine creates a per-sheet volatile index only while that sheet has volatile formulas, and frees it with the last one. Sheets without volatile formulas do no extra work for this index.

An unused `LET` binding does not mark a formula volatile. See [LET bindings](/docs/features/formulas/authoring-and-references/#let-bindings).

Volatile functions inside an iterative cycle run on each iteration. Random values can keep a cycle from settling. See [iterative calculation](/docs/features/formulas/iterative-calculation/).

`OFFSET` and `INDIRECT` select targets at runtime. See [OFFSET and INDIRECT](/docs/features/formulas/offset-and-indirect/).
