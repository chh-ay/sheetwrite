import { rangeContains } from "./store/ranges.js";
import type { UnloadedIssue } from "./store/unloaded-cells.js";
import type { CellAddress } from "./types/coordinates.js";

export interface RefusedEditDeps {
  /** In sheet rows; the first cell of a merge. */
  activeCell: () => CellAddress | null;
  isLoading: (addr: CellAddress) => boolean;
  /** The user can have scrolled away from the cell they typed into. */
  revealActiveCell: () => void;
  notify: (message: string) => void;
}

/** Why an edit over cells that are still loading changed nothing: beside the active cell, or in a notice when the cells are elsewhere. */
export class RefusedEdit {
  private shown: { readonly addr: CellAddress; readonly message: string } | null = null;

  constructor(private readonly deps: RefusedEditDeps) {}

  show({ ranges, message }: UnloadedIssue): void {
    const addr = this.deps.activeCell();
    if (!addr || !ranges.some((range) => rangeContains(range, addr))) {
      this.deps.notify(message);
      return;
    }
    this.shown = { addr, message };
    this.deps.revealActiveCell();
  }

  /** It ends when the user moves on or the cell loads. */
  message(): string | null {
    if (!this.shown) return null;
    const { addr, message } = this.shown;
    const active = this.deps.activeCell();
    if (
      active?.sheet === addr.sheet &&
      active.row === addr.row &&
      active.col === addr.col &&
      this.deps.isLoading(addr)
    ) {
      return message;
    }
    this.shown = null;
    return null;
  }
}
