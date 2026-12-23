---
title: Worker rendering
description: Paint the grid in a Web Worker with OffscreenCanvas, and fall back to the main thread when the browser can't.
order: 70
icon: worker
---

Sheetwrite paints on the main thread by default (`renderer: "canvas"`). When a
busy main thread could stall scrolling, paint in a Web Worker instead. The
worker draws into an OffscreenCanvas, and the rest of the grid works as before.

## Enabling it

Set `renderer: "worker"`. Vite, webpack 5 and Parcel build the worker for you,
so nothing else is needed with them. To confirm that the worker started, see
[Verify it actually started](#verify-it-actually-started).

```ts prelude="wasm" partial="requires surrounding host state" title="Partial example"
const grid = createGrid(host, { workbook, datasource, renderer: "worker" });
```

Pass `workerUrl` when no bundler builds the worker: you use no bundler, or
yours copies the file without building it. The URL must be the one the browser
fetches. The worker ships as `@sheetwrite/core/dist/worker.js`, exported as
`@sheetwrite/core/worker`. The browser's `Worker` and `URL` don't read package
exports, so `new URL("@sheetwrite/core/worker", import.meta.url)` gives a URL
that returns 404. Use one of these two recipes.

**Any setup:** the worker is an ES module that imports its sibling files, so
copying `worker.js` alone breaks it. Copy the package's whole `dist/` folder
into your static files, and pass the URL of the copied `worker.js`:

```sh verify title="Verified command"
cp -r node_modules/@sheetwrite/core/dist public/sheetwrite
```

```ts prelude="wasm" partial="requires surrounding host state" title="Partial example"
import { createGrid, initSheetwrite } from "@sheetwrite/core";

await initSheetwrite();

const grid = createGrid(host, {
  workbook,
  datasource,
  renderer: "worker",
  workerUrl: "/sheetwrite/worker.js",
});
```

**Vite:** import the worker with the `?worker&url` query. Vite bundles the
worker and its imports into one file and gives you its URL:

```ts prelude="wasm" partial="requires surrounding host state" title="Partial example"
import workerUrl from "@sheetwrite/core/worker?worker&url";
```

`workerUrl` accepts a `string | URL`.

## Verify it actually started

When the worker can't start, the grid paints on the main thread instead (see
[Automatic fallback](#automatic-fallback)). Check which one runs:

```ts prelude="wasm" partial="requires surrounding host state" title="Partial example"
grid.on("renderer-fallback", ({ error }) => {
  console.warn("Sheetwrite worker renderer unavailable, using canvas:", error);
});

if (grid.rendererKind() !== "worker") {
  // main-thread rendering is active
}
```


## How it works

- On mount the renderer constructs the `Worker`, creates a `<canvas>`, and
  transfers control of it to the worker with `transferControlToOffscreen()`. The
  worker paints into that `OffscreenCanvas` off the main thread.
- Layout, theme, viewport, and each painted window are posted to the worker as
  messages. The window snapshot is the same typed-array-backed `VisibleWindowView`
  the store produces, so it is cheap to transfer.
- Painting therefore continues smoothly even when the main thread is busy.

### Raw string IDs and epochs

<details>
<summary>Only for code that reads the WASM store directly</summary>

The grid handles this for you. It matters only if you read cells from the WASM store yourself, without the grid.

Each window snapshot stores repeated text once, in a shared string pool, and refers to it by a number (a string ID). Every `VisibleWindowView` carries a `stringPoolEpoch`, a counter that grows when the store reclaims unused strings. Its `stringPoolIds` and `stringPoolUpdateIds` are valid only in that epoch: after the counter changes, the same number may name different text. So never save raw string IDs as document values, and never keep an ID-to-text cache across an epoch change.

Before you pass IDs to `poolStrings`, check that `WindowView.stringPoolEpoch()` still equals `CellStore.stringPoolEpoch()`. For raw `persistedCellData` reads, record the store's epoch with the read and turn the IDs into text before anything else changes the store. If the epoch has changed, discard what you read and read it again.

</details>

## Automatic fallback

The grid creates the worker **before** it hands over the canvas. If that
fails, because the browser has no `OffscreenCanvas` or blocks the worker URL,
the grid paints on the main thread instead. It emits one
`renderer-fallback` event with a `SheetwriteError`. The grid keeps working:
worker rendering is an improvement, never a requirement.

The grid also falls back when the worker stops later: after a crash, a message
one side cannot read, no `ready` reply in 10 seconds, or a lost 2D context.
`error.context.failure` names the cause; see
[Error handling](/docs/concepts/error-handling/#recovery-by-boundary).

## Limitation: custom renderers draw in the DOM only

Custom cell renderers are functions, and functions can't be sent to a worker.
With `renderer: "worker"`, a renderer's `canvas` hook is ignored. Its `dom`,
`update` and `destroy` hooks still run on the main thread, in the DOM layer over
the canvas. If your [custom cell renderer](/docs/features/grid/options-and-presentation/#custom-cell-renderers)
draws on the canvas, use the main-thread `canvas` renderer.

## See also

- [Grid options and presentation](/docs/features/grid/options-and-presentation/#gridoptions) for `renderer` and `workerUrl`.
- [Concepts](/docs/concepts/runtime-ownership/#canvas-rendering-and-the-wasm-columnar-store) for the transferable window snapshot.
