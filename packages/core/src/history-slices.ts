import type { HistoryAction, HistoryPart } from "./history.js";
import { normalizedRange } from "./store/ranges.js";
import { isRowSliceable, RowSlicer } from "./store/row-slices.js";
import type { DocumentOp } from "./types/document.js";

/**
 * The undo of the rows that `slices` wrote, cut from `items`, which undo the
 * whole write they came from. Undo then leaves the rows protection kept.
 */
export function sliceInverse(
  items: ReadonlyArray<DocumentOp | HistoryPart>,
  slices: readonly DocumentOp[],
): HistoryAction {
  const spans = slices.flatMap((slice) => ("range" in slice ? [normalizedRange(slice.range)] : []));
  const action: HistoryAction = [];
  const add = (operation: DocumentOp): void => {
    if (!isRowSliceable(operation)) {
      action.push({ kind: "patches", patches: [operation] });
      return;
    }
    const slicer = new RowSlicer(operation);
    for (const span of spans) {
      const first = Math.max(span.start.row, slicer.bounds.start.row);
      const last = Math.min(span.end.row, slicer.bounds.end.row);
      const part = first <= last ? slicer.slice(first, last) : undefined;
      if (part) action.push({ kind: "patches", patches: [part] });
    }
  };

  for (const item of items) {
    if (!("kind" in item)) add(item);
    else if (item.kind === "rangeSnapshot") add(item.toPatch(item.range));
    else for (const operation of item.patches) add(operation);
  }
  return action;
}
