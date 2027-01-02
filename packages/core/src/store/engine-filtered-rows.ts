import type { CellStore } from "@sheetwrite/wasm";

import type { SheetId } from "../types/coordinates.js";
import type { SheetRegistry } from "./sheet-registry.js";

/**
 * Tells the engine which rows the filters of each sheet keep: SUBTOTAL and AGGREGATE skip the
 * others. The engine knows the rows hidden by hand itself. A view change only queues its sheet, and
 * {@link flush} sends each queued sheet once per transaction.
 *
 * Most workbooks have no formula that reads hidden rows. {@link flushWhenRead} keeps the rows
 * queued until the engine holds one, then sends the latest.
 */
export class EngineFilteredRows {
  private readonly kept_by_sheet = new Map<SheetId, Uint32Array>();
  private readonly sent_by_sheet = new Map<SheetId, Uint32Array>();
  private readonly pending = new Set<SheetId>();

  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
  ) {}

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
  }

  hasQueued(): boolean {
    return this.pending.size !== 0;
  }

  /** `kept` are ascending data rows, or `null` without a filter. It must not change later. */
  viewChanged(sheet: SheetId, kept: Uint32Array | null): void {
    if (kept) this.kept_by_sheet.set(sheet, kept);
    else this.kept_by_sheet.delete(sheet);

    // Rows compare by identity: a view computed again brings its new ones.
    if (this.sent_by_sheet.get(sheet) === this.kept_by_sheet.get(sheet)) this.pending.delete(sheet);
    else this.pending.add(sheet);
  }

  flush(): void {
    for (const sheet of this.pending) {
      const handle = this.sheets.handles.get(sheet);
      if (handle === undefined) continue;

      const kept = this.kept_by_sheet.get(sheet);
      if (!this.wasm.setFilteredRows(handle, kept)) {
        throw new RangeError(`invalid filtered rows for sheet: ${sheet}`);
      }
      if (kept) this.sent_by_sheet.set(sheet, kept);
      else this.sent_by_sheet.delete(sheet);
    }

    this.pending.clear();
  }

  flushWhenRead(): void {
    if (this.wasm.readsRowVisibility()) this.flush();
  }

  removeSheet(sheet: SheetId): void {
    this.kept_by_sheet.delete(sheet);
    this.sent_by_sheet.delete(sheet);
    this.pending.delete(sheet);
  }

  dispose(): void {
    this.kept_by_sheet.clear();
    this.sent_by_sheet.clear();
    this.pending.clear();
  }
}
