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
 * after another has applied, so a paste or fill captures nothing. Where array
 * formulas are involved, any edit can be refused.
 */
export function rollbackPrefix(patches: readonly DocumentOp[], touchesArrays: boolean): number {
  if (touchesArrays) return Math.max(0, patches.length - 1);

  for (let index = patches.length - 1; index > 0; index--) {
    const patch = patches[index];
    if (patch && REFUSABLE.has(patch.op)) return index;
  }
  return 0;
}
