import type { DocumentController } from "./document-controller.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import type { TransactionInverses } from "./transaction-inverses.js";
import type { DocumentOp } from "./types/document.js";
import type { Transaction } from "./types/transaction.js";

/**
 * Operations the engine never refuses (see `StoreDataEngineEffects.refused`), of which an edit can
 * have many. An operation missing here costs memory; a refusable one here would stop the workbook.
 */
const NEVER_REFUSED = new Set<DocumentOp["op"]>([
  "set",
  "setRange",
  "setBlock",
  "restoreBlock",
  "setRangeStyle",
  "clearRange",
  "setColumn",
  "setRowMeta",
]);

/**
 * How many leading operations a rollback may have to put back: those before
 * the last operation the engine may refuse. Zero when it can refuse none
 * after another has applied, so a paste or fill captures nothing.
 */
export function rollbackPrefix(patches: readonly DocumentOp[]): number {
  for (let index = patches.length - 1; index > 0; index--) {
    const patch = patches[index];
    if (patch && !NEVER_REFUSED.has(patch.op)) return index;
  }
  return 0;
}

/**
 * The transaction with the operations that were applied. One can be left out
 * while the engine adds a spill mark, so their number says nothing.
 */
export function appliedTransaction(transaction: Transaction, applied: DocumentOp[]): Transaction {
  const { patches } = transaction;
  const is_whole =
    applied.length === patches.length && applied.every((patch, index) => patch === patches[index]);

  return is_whole ? transaction : { ...transaction, patches: applied };
}

/** Undoes `applied`, the operations before a refused one, in the engine alone. */
export function takeBackApplied(
  controller: DocumentController,
  engine: StoreDataEngine,
  inverses: TransactionInverses | undefined,
  applied: readonly DocumentOp[],
  remoteLoad: boolean,
): void {
  if (applied.length === 0) {
    inverses?.dispose();
    engine.unsaved.forget();
    return;
  }

  if (!inverses) throw new Error("A refused transaction has no rollback");
  controller.rollBack(inverses, applied, (patches, unread) => {
    const effects = engine.applyPatches(patches, {
      remoteLoad,
      isRollback: true,
      captureChanges: false,
      origin: "undo",
    });
    if (effects.refused || effects.appliedPatches.length !== patches.length) {
      throw new Error("Transaction rollback failed");
    }

    engine.forgetCells(unread);
  });
  engine.unsaved.restore();
}
