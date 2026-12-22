import { shiftA1Refs } from "./a1.js";
import { type Corners, sizeOf } from "./array-formulas.js";
import { storeEngine } from "./store/engine-registry.js";
import type { ArraySize, CellStyle } from "./types/cell.js";
import type { CellAddress, SheetId } from "./types/coordinates.js";
import type { DocumentOp } from "./types/document.js";
import type { Store } from "./types/store.js";

/** A copied array: its first cell, by its place among the copied rows and columns. */
export interface CopiedArray {
  readonly row: number;
  readonly col: number;
  readonly value: { readonly kind: "formula"; readonly src: string; readonly array: ArraySize };
}

/**
 * What copying data rows `rows` of `sheet` gives for its array formulas, as in Excel: the copied
 * part of an array becomes an array of that size, with the references moved by the part's distance
 * from the array's first cell. Rows that a filter hides between the copied ones end a part.
 */
export function copiedArrays(
  store: Store,
  sheet: SheetId,
  rows: readonly number[],
  cols: { readonly first: number; readonly last: number },
): CopiedArray[] {
  const arrays = storeEngine(store)?.arraysOf(sheet);
  if (!arrays || arrays.isEmpty) return [];

  const copied: CopiedArray[] = [];
  for (let start = 0, end = 0; start < rows.length; start = end) {
    const first_row = rows[start]!;
    end = start + 1;
    while (rows[end] === first_row + end - start) end += 1;

    const copied_rows: Corners = [first_row, cols.first, first_row + end - start - 1, cols.last];
    for (const array of arrays.within(copied_rows)) {
      const [top, left] = array;
      const src = store.getFormula({ sheet, row: top, col: left });
      if (src === null) continue;

      const part = intersection(array, copied_rows);
      copied.push({
        row: start + part[0] - first_row,
        col: part[1] - cols.first,
        value: {
          kind: "formula",
          src: shiftA1Refs(src, part[0] - top, part[1] - left),
          array: sizeOf(part),
        },
      });
    }
  }

  return copied;
}

function intersection(one: Corners, other: Corners): Corners {
  return [
    Math.max(one[0], other[0]),
    Math.max(one[1], other[1]),
    Math.min(one[2], other[2]),
    Math.min(one[3], other[3]),
  ];
}

/** Whether the cell lies in an array formula of several cells, whose content can't change alone. */
export function isInArray(store: Store, { sheet, row, col }: CellAddress): boolean {
  return storeEngine(store)?.arraysOf(sheet).reachesInto([row, col, row, col]) ?? false;
}

/** Gives a cell exactly `style` and leaves its content alone, as pasting or filling formats does. */
export function styleOnly({ sheet, row, col }: CellAddress, style: CellStyle): DocumentOp[] {
  const range = { sheet, start: { row, col }, end: { row, col } };
  return [
    { op: "setRangeStyle", range, style: null },
    { op: "setRangeStyle", range, style },
  ];
}
