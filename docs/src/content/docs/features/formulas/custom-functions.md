---
title: Custom functions
description: Give formulas JavaScript functions, synchronous or async, through the functions add-on, with metadata that formula help reads.
order: 90
icon: function
---

```ts prelude="core" partial="requires a host and a workbook with an empty sheet1" title="Give every grid a custom function"
import { functionsAddon } from "@sheetwrite/core/functions";

const grid = await createGrid(host, {
  workbook,
  engine: {
    addons: [
      functionsAddon([
        {
          metadata: {
            name: "TAXRATE",
            description: "Sales tax rate of a region.",
            arguments: [
              { name: "region", description: "A country code, such as EU.", types: ["text"] },
            ],
            returnKind: "number",
            examples: ['=TAXRATE("EU")'],
          },
          implementation: (region) => (region === "EU" ? 0.2 : 0.07),
        },
      ]),
    ],
  },
});
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 }, value: { kind: "literal", value: "EU" } },
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 1 },
      value: { kind: "formula", src: "=TAXRATE(A1)*100" } },
  ],
});
```

<div class="sw-grid-result" data-caption="Result: B1 calls the custom function">

| EU | **20** |
| --- | --- |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Give a grid a custom function"
import { createGrid } from "@sheetwrite/core";
import { functionsAddon } from "@sheetwrite/core/functions";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const grid = await createGrid(host, {
  engine: {
    addons: [
      functionsAddon([
        {
          metadata: {
            name: "TAXRATE",
            description: "Sales tax rate of a region.",
            arguments: [
              { name: "region", description: "A country code, such as EU.", types: ["text"] },
            ],
            returnKind: "number",
            examples: ['=TAXRATE("EU")'],
          },
          implementation: (region) => (region === "EU" ? 0.2 : 0.07),
        },
      ]),
    ],
  },
  workbook: {
    activeSheet: "sheet1",
    sheets: [{
      id: "sheet1", name: "Sheet1", rowCount: 1,
      columns: [
        { key: "region", header: "Region", width: 120 },
        { key: "rate", header: "Rate %", width: 120 },
      ],
    }],
  },
  data: { rowCount: 1, columns: { region: [null], rate: [null] } },
});

grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 }, value: { kind: "literal", value: "EU" } },
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 1 },
      value: { kind: "formula", src: "=TAXRATE(A1)*100" } },
  ],
});
```

</details>

## Registration

Every custom function is ready when the first grid is created.

Import `functionsAddon` from `@sheetwrite/core/functions`. An application that does not import this entry carries none of its JavaScript.

Each function is `{ metadata, implementation }`. The functions given to `functionsAddon([...])` apply to the grid that installs the add-on and to every later one. In React, Vue or Svelte, call `await initSheetwrite({ addons: [functionsAddon([...])] })` before the component mounts. Functions for one grid go in its settings, and apply to that grid only:

```ts prelude="core" partial="requires functionsAddon() in the engine.addons of the page's first grid" title="A function for one grid"
const rates = await createGrid(host, {
  workbook,
  addons: {
    functions: [
      {
        metadata: { name: "FXRATE", description: "Exchange rate to EUR.", arguments: [], returnKind: "number" },
        implementation: () => 0.92,
      },
    ],
  },
});
```

A grid-specific function replaces a function of the add-on with the same name in that grid. Functions register when the grid is created; there is no later add or remove. Names are not case-sensitive.

A name must start with a letter or `_` and contain only letters, digits, `_` and `.`. A name that is a built-in function or a cell reference, such as `A1` or `R1C1`, or malformed metadata, makes `createGrid` reject with a `SheetwriteError` with code `invalid-function`.

## Arguments and results

The engine calls the function during recalculation.

- A scalar argument or a single cell arrives as a number, text, boolean, or `null` for an empty cell.
- A range or an array of more than one cell arrives as an array of rows.
- An omitted argument arrives as `null`.
- An argument that is an error, or a range that contains an error, skips the call. The formula shows that error.

The function returns a number, text, boolean, or `null` for an empty result, or a promise of one for a value that arrives later; see [Async functions](#async-functions). It can also return an error, as Excel's custom functions can: `{ kind: "error", error: "#N/A" }` shows `#N/A`. The errors it can return are `#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!` and `#N/A`. A thrown error, or any other value, shows `#VALUE!`. A number that is not finite shows `#NUM!`. A failure never stops recalculation.

The function must not read calculated cells or change the store. The store is busy while it calculates. Reads that need the engine, such as `getCell`, and changes such as `applyTransaction` throw a `SheetwriteError` with code `blocked` before they reach the engine. If the function does not catch it, the formula shows `#VALUE!`. The document stays as it was. Use the arguments instead.

## Async functions

A function whose value comes from elsewhere, such as a server lookup, returns a promise. As in Excel, the formula shows `#BUSY!` until the promise settles, then its result, and the formulas that read the cell recalculate. `#BUSY!` passes on to those formulas like any error, so `=IFERROR(QUOTE(A2), "…")` shows the fallback while the call runs.

```ts prelude="core" partial="requires a host, a workbook and a quote endpoint" title="A cancelable server lookup"
import { functionsAddon } from "@sheetwrite/core/functions";

const grid = await createGrid(host, {
  workbook,
  engine: {
    addons: [
      functionsAddon([
        {
          metadata: {
            name: "QUOTE",
            description: "Last price of a ticker.",
            arguments: [{ name: "ticker", types: ["text"] }],
            returnKind: "number",
          },
          cancelable: true,
          async implementation({ signal }, ticker) {
            const response = await fetch(`/quotes/${encodeURIComponent(String(ticker))}`, { signal });
            if (response.status === 404) return { kind: "error", error: "#N/A" };
            if (!response.ok) throw new Error(`Quote failed: ${response.status}`);
            return ((await response.json()) as { price: number }).price;
          },
        },
      ]),
    ],
  },
});
```

- Formulas that call the function with the same arguments share one call, and its result. A later formula with those arguments shows the result at once, without a new call. A [volatile](#volatility) function calls again at each recalculation.
- A settled call recalculates only the formulas that call the function, and the formulas that read them, in one change event. Calls that settle together recalculate together.
- A rejected promise shows `#VALUE!`, as in Excel.
- While calls run, the grid shows [progress](/docs/features/grid/notices-and-progress/#progress) such as `Waiting on 3 results`. Its Cancel aborts every running call: the formulas show `#VALUE!` until they calculate again, which calls the function again.
- With `cancelable: true`, the function receives a call object first, then the formula's arguments. Its `signal` aborts when no formula waits for the result any more: the cell that asked was edited, cleared, or recalculated with other arguments, or the grid was destroyed. Its `cell` is the cell whose formula asked first, or `null` for a formula no cell holds. A result that arrives after the abort is dropped.
- Formulas calculate whether or not they are on screen, as in Excel. To load values only for the rows on screen, and abort them when the view moves on, use a [datasource](/docs/features/data/datasources/).
- `await whenFormulasCalculated(store)`, from `@sheetwrite/core/functions`, resolves once no call runs and every result is in its cell. Pass `grid.store` for a grid.
- An XLSX export writes a formula that shows `#BUSY!` without a saved result, so Excel calculates it when it opens the file.

## Volatility

Set `volatile: true` in the metadata for a function whose result can change without a change in its arguments. A volatile function runs again on every edit and on `store.recalculateVolatile()`, as [`RAND`](/docs/features/formulas/volatile-functions/) does. Other functions run again only when their arguments change.

## Snapshots and collaboration

Snapshots, history and collaboration keep only the formula text. A store loaded from a snapshot outside a grid shows `#NAME?` for a custom function. Each client calculates custom functions locally, so each client must give its grids the same functions to show the same values.

## In the ribbon and toolbar

[Insert Function](/docs/features/grid/editing-and-clipboard/#insert-function) lists custom functions with the built-in ones, under **Custom** or the `category` in their metadata, and asks for their arguments. Formula autocomplete and the argument guide list custom functions with the built-in functions; see [Formula help](/docs/features/formulas/formula-help/). See [Toolbar and ribbon](/docs/features/grid/toolbar-and-ribbon/#ribbon).

## Function metadata

`await listFunctions(store)`, imported with `import { listFunctions } from "@sheetwrite/core/functions"`, returns one list of `FormulaFunctionMetadata`: the built-in functions of the engine, then the custom functions of the store in the order the grid registered them. Pass `grid.store` for a grid. The table of built-in functions loads on the first call, so an application that never asks for it does not download it. Built-in and custom functions use the same fields:

| Field | Meaning |
| --- | --- |
| `name` | Upper-case function name. |
| `description` | One sentence about what the function returns. |
| `category` | Optional. The category Insert Function lists the function in, such as `Financial`. |
| `arguments` | `name`, `description`, `types`, `optional` and `repeating` for each argument. The `description` is one short sentence that Function Arguments and the argument guide show. |
| `returnKind` | The kind of result, for example `number` or `text`. |
| `examples` | Optional example formulas. |
| `volatile` | Whether the function runs again on every edit. |
