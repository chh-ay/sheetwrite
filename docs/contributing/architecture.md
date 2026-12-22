# Architecture

Four parts do the work behind a grid on a page. This page says what each one
owns, then follows one edit and one frame through them. File names are under
`packages/core/src` unless they say otherwise; each file's header says more.

## Who owns what

| Part | Files | Owns | Never touches |
|---|---|---|---|
| Engine | `crates/engine` (Rust), exported to JavaScript by `crates/wasm`, compiled to WebAssembly into `packages/wasm`, loaded by `engine.ts` | Cell values and formulas, the dependency graph, recalculation, the formula language, number formats for `TEXT` | The DOM, listeners, undo |
| Store | `store.ts` (`SheetwriteStore`) and `store/data-engine.ts` | The workbook object and the engine's `CellStore` beside it; the one place a transaction is admitted, applied and announced; the epoch | The DOM, undo |
| Document controller | `document-controller.ts` | Local policy around an edit, the inverse operations it captures, the undo and redo stacks | The DOM, painting |
| Grid | `grid.ts` (`GridImpl`) and the controllers it builds | The host element's DOM, input, selection, the clipboard, what each frame reads and paints | Cell values: it reads them from the store and writes through it |

The store's checks are pure functions in `document-protocol.ts` (the limits of
a transaction and of a snapshot, and the shape of each operation).

The grid builds its controllers once, in its constructor:
`InteractionSessions` (pointer and keys), `ClipboardController`,
`DocumentController`, `OverlayPainter` (the DOM over the canvas),
`ReadWindowController` (each frame's reads and paint), and the datasource and
geometry controllers. Each gets an options object of the state and callbacks
it uses, not the grid itself.

A store works without a grid: a host can create a `SheetwriteStore`, apply
transactions and read cells in Node. A grid always has a store: the host
passes one to `createGrid`, or the grid creates one and disposes it with
itself.

## An edit

Typing `5` into B2 and pressing Enter:

1. **Input.** `InteractionSessions` owns the open cell editor. On Enter it
   parses the entry (`cell-input.ts`) into a `set` operation and hands it to
   the grid.
2. **Admission.** `GridImpl.applyTransaction` measures the operations against
   the transaction limits (`validateTransactionResources`,
   `admitTransactionResources`); one over a limit is rejected here, before
   anything changes.
3. **Policy and undo.** `DocumentController.commit` captures the inverse of
   each operation from the current state, then applies them through the store.
4. **Application.** `SheetwriteStore` admits the transaction again (a direct
   caller skips the grid), checks the epoch and the local mutation policy
   (sheet protection and the host's permission callbacks, which may drop or
   change operations), then hands the operations to its data engine.
   The data engine applies them to the workbook object and to the engine's
   `CellStore`, which recalculates the cells that depend on B2. All or
   nothing: when the engine refuses an operation, the ones before it are
   rolled back.
5. **Announcement.** The store bumps its epoch and emits one `change` event
   with the applied operations and their effects.
6. **History.** Back in the document controller, the captured inverses of the
   operations that applied become one undo step.
7. **Repaint.** The grid's `change` listener invalidates the read window
   (`ReadWindowController.invalidateData`) and schedules a frame.

A remote edit from a `SyncCoordinator` (`sync.ts`) enters at step 4 with
source `remote`: no local policy, no undo step. Pending local edits are
rebased over it first (`rebase.ts`).

## A frame

1. **Schedule.** `ReadWindowController.schedule` asks for one animation frame;
   further requests before it runs are folded into it.
2. **Plan.** On the frame it works out the rows and columns in view, plus a
   lead around them, from the scroll position and the geometry.
3. **Read.** If the window, the store's epoch or the data invalidation changed
   since the last frame, it reads the window from the store
   (`getVisibleWindow`, decoded by `store/window-reader.ts`); otherwise it
   reuses the last one. Cells a datasource has not loaded yet are requested
   and paint as loading.
4. **Paint.** The renderer paints the window: `CanvasRenderer` on the main
   thread, or `worker-renderer.ts`, which sends it to the paint worker
   (`worker.ts`). Both call the same `paintFrame` (`canvas-paint.ts`).
5. **Overlay.** `OverlayPainter` updates the DOM over the canvas: the
   selection, the cut marquee, search matches, presence and notes.

A scroll that keeps the same row and column window (it includes an overscan
margin) repaints without step 3.
