---
"@sheetwrite/core": minor
"@sheetwrite/wasm": minor
---

`engineMemoryBytes()` gives the memory that the engine has reserved, in bytes. All grids of a page share it. It isn't the size of a workbook, and it never falls by itself, only after `releaseEngineMemory()`.

**Breaking:** the report that split this memory into 18 parts is gone: `grid.getRuntimeResourceSnapshot()`, the store's method of the same name, `resetRuntimeResourceAccounting()` and `withResourceOperation()`.

```ts
// Before
const report = await grid.getRuntimeResourceSnapshot("scroll", "settled");
const bytes = report.wasm.wasmCommittedBytes;

// After
import { engineMemoryBytes } from "@sheetwrite/core";
const bytes = engineMemoryBytes();
```

What else was in the report:

- **The browser's own figures** (`report.runtime`): read `performance.memory`, or `process.memoryUsage()` in Node and Bun.
- **The pages that a data source keeps:** `store.getPagedStats(sheet)`, as before.
- **The size of each part, the texts and tiles that a grid caches, and the counts of calls into the engine:** gone, without a replacement.

These exports of `@sheetwrite/core` go with it: `assertRuntimeResourceSnapshot`, `createRuntimeResourceSnapshot`, `decodeStoreMemoryStats`, `diffRuntimeResourcePhases`, `emptyStoreMemoryStats`, `observeRuntimeMemory`, `RUNTIME_RESOURCE_SCHEMA_VERSION`, `STORE_MEMORY_HASH_ESTIMATE_VERSION`, `STORE_MEMORY_PROTOCOL_VERSION`, `WASM_MEMORY_OWNERS` and their types. `VisibleWindowView` loses `ffiBoundaryCalls`, `ffiInputBytes` and `ffiLargestTransferBytes`, and `SheetwriteErrorOperation` loses `"resource-diagnostics"`. In `@sheetwrite/wasm`, `CellStore` loses `memoryStats()` and `wasmCommittedBytes()`; read `getMemory().buffer.byteLength`.
