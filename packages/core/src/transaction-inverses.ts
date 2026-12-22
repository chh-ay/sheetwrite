// What undoes a transaction. Each operation's inverse is read just before that operation applies,
// so it describes the sheet that undoing the operations after it brings back.

import type { CapturedInverse, InversePart } from "./history-cells.js";
import type { HistoryAction } from "./history.js";
import { UnloadedCells, unloadedCellsIssue, type UnloadedIssue } from "./store/unloaded-cells.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

export interface AppliedInverse {
  action: HistoryAction;
  unread: Range[];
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

  /** Undoes `applied` from its last operation to its first; the parts of one keep their order. */
  take(applied: readonly DocumentOp[]): AppliedInverse {
    const action: HistoryAction = [];
    const unread: Range[] = [];
    let left = applied.length;
    for (let step = this.steps.pop(); step; step = this.steps.pop()) {
      const { patch, inverse } = step;
      if (patch !== applied[left - 1]) {
        disposeParts(inverse.parts);
        continue;
      }
      left--;
      for (const part of inverse.parts) {
        action.push("kind" in part ? part : { kind: "patches", patches: [part] });
      }
      if (inverse.kind === "incomplete") unread.push(...inverse.unread);
    }
    return { action, unread };
  }

  dispose(): void {
    for (const { inverse } of this.steps.splice(0)) disposeParts(inverse.parts);
  }
}

const requested = new WeakMap<object, TransactionInverses>();

/** Makes the store fill `inverses` while it applies `transaction`. */
export function withInverses<T extends object>(transaction: T, inverses: TransactionInverses): T {
  requested.set(transaction, inverses);
  return transaction;
}

export function takeRequestedInverses(transaction: object): TransactionInverses | undefined {
  const inverses = requested.get(transaction);
  requested.delete(transaction);
  return inverses;
}
