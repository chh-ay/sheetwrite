# @sheetwrite/react

React components for Sheetwrite.

## Install

```sh
npm install @sheetwrite/react   # or: pnpm add, yarn add, bun add
```

React 18 or newer is a peer dependency. Core and WASM are runtime dependencies of the adapter.

## Data-first component

```tsx
import { Sheetwrite } from "@sheetwrite/react";
import "@sheetwrite/react/styles.css";

<Sheetwrite
  columns={[
    { key: "name", title: "Name" },
    { key: "price", title: "Price", type: "number" },
  ]}
  defaultRows={products}
  height={500}
  onGridChange={(event) => console.log(event.source, event.transaction.patches)}
/>;
```

`defaultRows` seeds an uncontrolled grid. It is never mutated. Changing its identity deliberately creates a new grid generation; later grid edits are owned by the grid, not synchronized back into the input array.

`onGridChange` observes the complete transaction. Do not persist only
`event.changes`; use `event.transaction.patches` or attach `SyncCoordinator` from
`@sheetwrite/core/sync` to the ready `Grid` for mutation IDs, acknowledgements,
retry, and remote ordering.

Use `height={500}` for a fixed host or `fill` to occupy an already-sized ancestor. `fill` requires an ancestor with available height.

The component loads the engine on client mount. `fallback` covers the grid until its first values show, and shows after an initialization failure. `onInitializationError(error)` observes failures. `wasmSource` is the advanced explicit-source escape hatch.

## New in 0.7.0

- Install add-ons once with `initSheetwrite({ addons: [...] })` from `@sheetwrite/core` before the component mounts. The `addons` prop gives one grid its own add-on settings, such as `addons={{ queries: { fetchSource } }}`. See [Add-on registration](https://www.sheetwrite.dev/docs/start/upgrade-to-0-7-0/#add-on-registration).
- Enable the Keyboard shortcuts panel with `config={{ keyboardSettings: true }}`, and store the user's keys from `onKeyBindingsChange`. The compact ribbon is `config={{ ribbon: { mode: "compact" } }}`.
- Sort moves the cells; `grid.setViewSort` is the display-only sort. Columns without a `type` use the new `general` type. See the [0.7.0 release notes](https://www.sheetwrite.dev/docs/releases/0.7.0/) and the [upgrade guide](https://www.sheetwrite.dev/docs/start/upgrade-to-0-7-0/).

## New in 0.6.0

- Enable the opt-in ribbon with `config={{ ribbon: true }}`. It loads only when requested. See [Toolbar and ribbon](https://www.sheetwrite.dev/docs/features/grid/toolbar-and-ribbon/).
- Use the ready `Grid` and `grid.summarizeSelection(signal?)` for a custom status bar. The core shell shows Average, Count and Sum. See [Status bar](https://www.sheetwrite.dev/docs/features/grid/status-bar/).
- Core adds packed large undo and sync commits that do not scan the pending queue. Both formula engines add volatile functions, reference operators and iterative calculation. See [Editing and clipboard](https://www.sheetwrite.dev/docs/features/grid/editing-and-clipboard/), [Collaboration](https://www.sheetwrite.dev/docs/features/collaboration/) and [Engine families](https://www.sheetwrite.dev/docs/start/engine-families/).

## Advanced component

```tsx
import { SheetwriteGrid } from "@sheetwrite/react";
import "@sheetwrite/react/styles.css";

<SheetwriteGrid
  ref={gridRef}
  workbook={workbook}
  data={data}
  presentation="data-grid"
  editors={editors}
  fill
/>;
```

Reset-bound inputs are `workbook`, `data`, `datasource`, `datasourceStorage`,
`presentation`, `editors`, `protectionResolver`, `mutationPolicy`,
`transactionResourceLimits`, `hyperlinkActivation`, `addons`, `renderer`,
`workerUrl`, and `renderers`. They replace the grid. Live inputs are `theme`,
`readOnly`, `config`, `overscan`, and `minColumns`.

`ref` receives the current `Grid` before `onReady({ grid, generation, reason })` runs and clears on replacement or unmount. Reasons are `initial`, `input-reset`, and `renderer-reset`.

Readiness observes the latest committed live options. A throwing ref or ready
callback retires the new Grid; consumer errors are not initialization failures.
Omitted `renderer` and `"canvas"` are equivalent. Changing an explicit
`wasmSource` after readiness preserves the Grid and retains the loader's
first-source warning.

Grid events use collision-free names: `onGridChange`, `onRowDelta`, `onViewportChange`, `onSelectionChange`, `onEditBegin`, `onEditCommit`, `onSearch`, `onCommandStateChange`, `onActiveSheetChange`, `onMutationRejected`, `onRendererFallback`, `onDatasourceError`, `onDataProblem`, `onExportError`, and `onKeyBindingsChange`. Native host `onChange` and `onScroll` remain ordinary DOM handlers.

To start a grid without the component, use `await createGrid(host, { workbook, data })` from `@sheetwrite/core`; it loads the engine by itself. See [installation](https://www.sheetwrite.dev/docs/start/installation/), [React tutorial](https://www.sheetwrite.dev/docs/tutorials/excel-in-react/), and [collaboration](https://www.sheetwrite.dev/docs/features/collaboration/).

XLSX is not installed by this adapter. If the toolbar configuration enables
XLSX export, install `@sheetwrite/xlsx` and call
`initSheetwrite({ addons: [xlsxAddon()] })` before the action (or lazily inside its handler).
CSV/TSV require no optional package.

For workbook streaming and kept XLSX parts, use the registered core workbook
APIs. See [Large files and streaming](https://www.sheetwrite.dev/docs/import-export/large-files-and-streaming/)
and [Kept parts and round trips](https://www.sheetwrite.dev/docs/import-export/kept-parts-and-round-trips/).
