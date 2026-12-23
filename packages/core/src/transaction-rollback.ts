import type { DocumentController } from "./document-controller.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import type { TransactionInverses } from "./transaction-inverses.js";
import type { DocumentOp } from "./types/document.js";

/**
 * The operations the engine can refuse (see `StoreDataEngineEffects.refused`).
 * Only the operations before the last of these can need a rollback.
 */
const REFUSABLE = new Set<DocumentOp["op"]>([
  "moveCells",
  "moveRows",
  "moveColumns",
  "permuteRows",
  "addMerge",
]);

/**
 * How many leading operations a rollback may have to put back: those before
 * the last operation the engine can refuse. Zero when it can refuse none
 * after another has applied, so a paste or fill captures nothing.
 */
export function rollbackPrefix(patches: readonly DocumentOp[]): number {
  for (let index = patches.length - 1; index > 0; index--) {
    const patch = patches[index];
    if (patch && REFUSABLE.has(patch.op)) return index;
  }
  return 0;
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
