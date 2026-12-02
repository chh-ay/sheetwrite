import { createGrid, initSheetwrite, MemoryPersistenceAdapter } from "@sheetwrite/core";
import { SyncCoordinator } from "@sheetwrite/core/sync";

// The sync entry resolves from the packed package and carries the coordinator;
// the core page, which imports only the root, must not.
await initSheetwrite();
const host = document.createElement("div");
document.body.append(host);
const grid = createGrid(host, { data: {} as never, workbook: {} as never });
new SyncCoordinator(grid, new MemoryPersistenceAdapter(), {
  documentId: "fixture",
  serverVersion: 0,
});
