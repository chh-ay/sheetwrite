import { isAxisEdit } from "../operation-facts.js";
import type { Range } from "../types/coordinates.js";
import type { DocumentOp } from "../types/document.js";

/**
 * The cells that no page had brought before a transaction, which its rollback makes unread again.
 * Their places are those before the operation that wrote them, so the rollback names them while the
 * sheet is as it was then: before it takes back an earlier operation that moved cells.
 *
 * It goes with this rollback once the grid's edits are made in Rust, where the cells before a change
 * hold by themselves that they weren't loaded.
 */
export class UnreadCells {
  private readonly before_moves = new Map<DocumentOp, Range[]>();
  private waiting: Range[] = [];
  private is_named = false;

  get isEmpty(): boolean {
    return this.waiting.length === 0 && this.before_moves.size === 0;
  }

  /** `way_back` undoes a step. The steps come from the last to the first, as they are taken back. */
  addStep(
    way_back: readonly (DocumentOp | { readonly kind: string })[],
    unread: readonly Range[],
  ): void {
    if (this.waiting.length > 0) {
      const move = way_back.find((part) => "op" in part && movesCells(part));
      if (move && "op" in move) {
        this.before_moves.set(move, this.waiting);
        this.waiting = [];
      }
    }
    this.waiting.push(...unread);
  }

  /** Those to name before `operation` applies. */
  takeBefore(operation: DocumentOp): readonly Range[] {
    const ranges = this.before_moves.get(operation);
    if (!ranges) return [];
    this.before_moves.delete(operation);
    return ranges;
  }

  /** Those to name once every operation has applied. */
  takeRest(): readonly Range[] {
    if (this.before_moves.size > 0) {
      throw new Error("A rollback left out an operation that moves unread cells back");
    }
    this.is_named = true;
    return this.waiting;
  }

  /** The store of a host may not pass the options on. */
  requireNamed(): void {
    if (!this.is_named) throw new Error("A rollback left cells loaded that no page has brought");
  }
}

/** An added sheet has no unread cells, and nothing follows on a removed one. */
function movesCells(operation: DocumentOp): boolean {
  return isAxisEdit(operation) || operation.op === "moveCells" || operation.op === "permuteRows";
}
