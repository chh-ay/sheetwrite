import type { CellStore } from "@sheetwrite/wasm";

import type { DocumentOp, MutationIssue } from "../types/document.js";
import type { SheetRegistry } from "./sheet-registry.js";
import { unsavedCellsIssue } from "./unsaved-cells-plan.js";

/** The cells that a data source hasn't saved yet. A store without one has none. */
export class UnsavedCells {
  private is_kept = false;
  /** Stored edits that can still be taken back: all of them or none, the last one first. */
  private replay_count = 0;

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

  /** Before a transaction. A single operation is applied as a whole or not at all. */
  keep(patches: readonly DocumentOp[]): void {
    this.is_kept = this.limit !== null && patches.length > 1;
    if (this.is_kept) this.wasm.keepUnsavedCells();
  }

  /** After a transaction that was applied. */
  forget(): void {
    if (this.is_kept) this.wasm.forgetUnsavedCells();
    this.is_kept = false;
  }

  /** After a rollback: exactly the cells of `keep` are unsaved. */
  restore(): void {
    if (this.is_kept) this.wasm.restoreUnsavedCells();
    this.is_kept = false;
  }

  /** Before a stored edit. Each call needs an {@link endReplay}. */
  beginReplay(): void {
    if (this.limit === null) return;
    if (this.replay_count === 0) this.wasm.keepUnsavedCells();
    this.replay_count += 1;
  }

  /** Once the first of them is taken back, exactly the cells from before it are unsaved. */
  endReplay(is_taken_back: boolean): void {
    if (this.limit === null) return;
    this.replay_count -= 1;
    if (this.replay_count > 0) return;
    if (is_taken_back) this.wasm.restoreUnsavedCells();
    else this.wasm.forgetUnsavedCells();
  }
}
