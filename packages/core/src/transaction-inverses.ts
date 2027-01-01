// What undoes a transaction. Each operation's inverse is read just before that operation applies,
// so it describes the sheet that undoing the operations after it brings back.

import type { CapturedInverse, InversePart } from "./history-cells.js";
import type { HistoryAction } from "./history.js";
import { isAxisEdit } from "./operation-facts.js";
import { UnloadedCells, unloadedCellsIssue, type UnloadedIssue } from "./store/unloaded-cells.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { TransactionApplicationOptions } from "./types/transaction.js";

export interface AppliedInverse {
  action: HistoryAction;
  unread: UnreadCells;
}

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

  /** The steps come from the last to the first, as they are taken back. */
  addStep({ parts }: CapturedInverse, unread: readonly Range[]): void {
    if (this.waiting.length > 0) {
      const way_back = parts.find((part) => "op" in part && movesCells(part));
      if (way_back && "op" in way_back) {
        this.before_moves.set(way_back, this.waiting);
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

function movesCells(operation: DocumentOp): boolean {
  return (
    isAxisEdit(operation) ||
    operation.op === "moveCells" ||
    operation.op === "permuteRows" ||
    operation.op === "addSheet" ||
    operation.op === "removeSheet"
  );
}

export function disposeParts(parts: readonly InversePart[]): void {
  for (const part of parts) if ("kind" in part && part.kind === "rangeSnapshot") part.dispose();
}

export function incompleteIssue(inverse: CapturedInverse, index: number): UnloadedIssue | null {
  return inverse.kind === "complete"
    ? null
    : unloadedCellsIssue(new UnloadedCells(inverse.unread), index);
}

export class TransactionInverses {
  private readonly steps: { readonly patch: DocumentOp; readonly inverse: CapturedInverse }[] = [];

  constructor(
    private readonly read: (operations: readonly DocumentOp[]) => CapturedInverse[],
    /** Undo refuses an operation over unread cells; a rollback makes them unread again. */
    private readonly purpose: "undo" | "rollback",
  ) {}

  /** `operations` is one operation, or several `set`s, which move no cell the others read. */
  before(operations: readonly DocumentOp[], index: number): UnloadedIssue | null {
    for (const [offset, inverse] of this.read(operations).entries()) {
      const patch = operations[offset]!;
      this.steps.push({ patch, inverse });
      // Excel cannot undo deleting a sheet either; the commit then ends the history.
      if (this.purpose === "rollback" || patch.op === "removeSheet") continue;
      const issue = incompleteIssue(inverse, index + offset);
      if (issue) return issue;
    }
    return null;
  }

  /** Adds what the inverse read before `operation` could not know: what applying it took. */
  after(operation: DocumentOp, restores: readonly DocumentOp[]): void {
    const step = this.steps.at(-1);
    if (step?.patch !== operation || restores.length === 0) return;

    const { inverse } = step;
    const parts = [...inverse.parts, ...restores];
    this.steps[this.steps.length - 1] = { patch: operation, inverse: { ...inverse, parts } };
  }

  /**
   * Undoes `applied` from its last operation to its first; the parts of one keep their order.
   * Null when an inverse is missing: a host's wrapper of the store may not pass the options on.
   */
  take(applied: readonly DocumentOp[]): AppliedInverse | null {
    const action: HistoryAction = [];
    const unread = new UnreadCells();
    let left = applied.length;
    // The store of a host may return copies of the operations.
    const is_all_applied = this.steps.length === applied.length;

    for (let step = this.steps.pop(); step; step = this.steps.pop()) {
      const { patch, inverse } = step;
      if (!is_all_applied && patch !== applied[left - 1]) {
        disposeParts(inverse.parts);
        continue;
      }

      left--;
      for (const part of inverse.parts) {
        action.push("kind" in part ? part : { kind: "patches", patches: [part] });
      }
      unread.addStep(inverse, inverse.kind === "incomplete" ? inverse.unread : []);
    }

    if (left > 0) {
      disposeParts(action);
      return null;
    }

    return { action, unread };
  }

  dispose(): void {
    for (const { inverse } of this.steps.splice(0)) disposeParts(inverse.parts);
  }
}

/**
 * What `SheetwriteStore.applyTransaction` accepts besides its published options. An option, not a
 * third argument: a host may wrap that method, and a wrapper passes the options on.
 */
export interface InverseApplicationOptions extends TransactionApplicationOptions {
  /** Filled while the transaction applies. */
  readonly inverses?: TransactionInverses;
  /** For a transaction that is a rollback. */
  readonly unread?: UnreadCells;
}
