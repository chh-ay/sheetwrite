---
"@sheetwrite/core": minor
---

`await createGrid(...)` is the one way to start a grid on a page. It loads the engine by itself. On a page's first start, the values show before the promise resolves. What a person types or clicks in that time waits, and the grid then does it in order.

**Breaking:** `createGrid`, `createGridController` of `@sheetwrite/core/adapter` and `createSpreadsheetShell` of `@sheetwrite/core/shell` return promises. Await them. TypeScript shows each place that uses the result.

```ts
// Before
await initSheetwrite();
const grid = createGrid(host, { workbook, data });

// After
const grid = await createGrid(host, { workbook, data });
```

Remove `await initSheetwrite()` from a page that only makes a grid: while you wait for it, no values show. It stays for code that uses the engine without a grid, such as stores, CSV, XLSX and formulas.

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

- `signal: AbortSignal` gives up a start, for example when a view goes away. The element is as before at once, and the promise rejects with the signal's reason.
- New types: `CreateGridOptions`, `GridEngineOptions`, `GridSettings` (the settings without `workbook` and `data`) and `GridStartOptions`.
