---
"@sheetwrite/core": minor
---

`await createGrid(...)` is the one way to start a grid on a page. It loads the engine by itself.

**Breaking:** `createGrid`, `createGridController` of `@sheetwrite/core/adapter` and `createSpreadsheetShell` of `@sheetwrite/core/shell` return promises. Await them. TypeScript shows each place that uses the result.

```ts
// Before
await initSheetwrite();
const grid = createGrid(host, { workbook, data });

// After
const grid = await createGrid(host, { workbook, data });
```

A page that only makes a grid no longer needs `await initSheetwrite()`. It stays for code that uses the engine without a grid, such as stores, CSV, XLSX and formulas.

**Breaking:** what `createGrid` threw is now a rejected promise. A `try` around a call without `await` no longer catches it.

**Breaking:** `createGridFromSnapshot` and `SnapshotGridOptions` are gone. Pass the document as `snapshot`, in place of `workbook` and `data`:

```ts
// Before
const grid = createGridFromSnapshot(host, saved, { readOnly: true });

// After
const grid = await createGrid(host, { snapshot: saved, readOnly: true });
```

- `engine: { source, preload, addons }` in the options takes the place of the call before the grid:

  ```ts
  // Before
  await initSheetwrite({ source, engine: { preload: ["finance"] }, addons: [chartsAddon()] });
  const grid = createGrid(host, { workbook });

  // After
  const grid = await createGrid(host, {
    workbook,
    engine: { source, preload: ["finance"], addons: [chartsAddon()] },
  });
  ```

- `signal: AbortSignal` gives up a start, for example when a view goes away while the engine loads. No grid is made, and the promise rejects with the signal's reason.
- New types: `CreateGridOptions`, `GridSettings` (the settings without `workbook` and `data`) and `GridStartOptions`.

**Breaking:** `initSheetwrite` takes the same options as `engine`, so `preload` is no longer nested. `EngineOptions` is the type for both, and `InitSheetwriteOptions` is gone:

```ts
// Before
await initSheetwrite({ engine: { preload: ["finance"] }, addons: [chartsAddon()] });

// After
await initSheetwrite({ preload: ["finance"], addons: [chartsAddon()] });
```

**What happens before you listen can be read at any time.** `grid.getLoadProblems()` returns what loading the data found, such as texts that don't fit a number column. `grid.isLoading()` tells whether the rows shown wait for their data source. Before, only the events `data-problem` and `loading-change` told this, and they can come before `await createGrid(...)` gives you the grid. When the worker renderer can't be used, the console now says why.
