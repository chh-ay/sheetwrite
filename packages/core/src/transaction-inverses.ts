// What undoes a transaction. Each operation's inverse is read just before that operation applies,
// so it describes the sheet that undoing the operations after it brings back.

import type { CapturedInverse, InversePart } from "./history-cells.js";
import type { HistoryAction } from "./history.js";
import { UnloadedCells, unloadedCellsIssue, type UnloadedIssue } from "./store/unloaded-cells.js";
import { UnreadCells } from "./store/unread-cells.js";
import type { DocumentOp } from "./types/document.js";
import type { TransactionApplicationOptions } from "./types/transaction.js";

export interface AppliedInverse {
  action: HistoryAction;
  unread: UnreadCells;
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
      unread.addStep(inverse.parts, inverse.kind === "incomplete" ? inverse.unread : []);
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
