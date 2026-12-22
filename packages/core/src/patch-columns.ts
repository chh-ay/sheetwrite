// The column a document op reaches, so the grid can add the blank columns
// it shows past a sheet's stored ones before the op writes there.

import { pictureAnchorCells } from "./picture.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";

/**
 * The sheet and the last column `patch` writes or anchors an object on, or
 * null for an op that reaches no column. A chart, slicer or picture dropped
 * on a blank column the view shows sits on that column, as a cell write does.
 */
export function patchColumnReach(patch: DocumentOp): { sheet: SheetId; col: number } | null {
  switch (patch.op) {
    case "set":
      return { sheet: patch.addr.sheet, col: patch.addr.col };
    case "setRange":
    case "setBlock":
    case "restoreBlock":
    case "setRangeStyle":
    case "clearRange":
      return {
        sheet: patch.range.sheet,
        col: Math.max(patch.range.start.col, patch.range.end.col),
      };
    case "setColumn":
      return { sheet: patch.sheet, col: patch.col };
    case "addMerge":
    case "removeMerge":
      return { sheet: patch.sheet, col: Math.max(patch.merge.c0, patch.merge.c1) };
    case "moveColumns":
      return { sheet: patch.sheet, col: Math.max(patch.from, patch.to) + patch.count - 1 };
    case "setChart":
      return { sheet: patch.sheet, col: patch.chart.anchor.col };
    case "setSlicer":
      return { sheet: patch.sheet, col: patch.slicer.anchor.col };
    case "setPicture": {
      const cells = pictureAnchorCells(patch.picture.anchor);
      if (cells.length === 0) return null;
      return { sheet: patch.sheet, col: Math.max(...cells.map((cell) => cell.col)) };
    }
    default:
      return null;
  }
}
