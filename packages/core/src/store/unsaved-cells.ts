import type { CellStore } from "@sheetwrite/wasm";

import type { DocumentOp, MutationIssue } from "../types/document.js";
import type { SheetRegistry } from "./sheet-registry.js";
import { unsavedCellsIssue } from "./unsaved-cells-plan.js";

/** The cells that a data source hasn't saved yet. A store without one has none. */
export class UnsavedCells {
  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
    /** Of each sheet; `null` without a data source. */
    private readonly limit: number | null,
  ) {}

  replaceEngine(wasm: CellStore): void {
    this.wasm = wasm;
  }

  /** Why `patches` would leave too many. */
  issue(patches: readonly DocumentOp[]): MutationIssue | null {
    if (this.limit === null) return null;
    return unsavedCellsIssue(this.wasm, this.sheets, patches, this.limit);
  }

  /** Before a transaction that may have to be rolled back; `forget` follows when it wasn't. */
  keep(): void {
    if (this.limit !== null) this.wasm.keepUnsavedCells();
  }

  forget(): void {
    if (this.limit !== null) this.wasm.forgetUnsavedCells();
  }

  /** The limit doesn't stop `restore`. After it, exactly the cells of `keep` are unsaved. */
  rollBack(restore: () => void): void {
    if (this.limit !== null) this.wasm.beginRollback();
    restore();
    if (this.limit !== null) this.wasm.endRollback();
  }
}
