// What a cell shows: its own style over its column's, and the column's number format where the cell
// has none. This is the only code that puts the two together; `scripts/check-cell-look.ts` finds
// any other.

import type { CellStyle, Column } from "./types/cell.js";

type StyledColumn = Pick<Column, "cellStyle" | "numberFormat">;

const NO_STYLE: CellStyle = Object.freeze({});

function shows_through(column: StyledColumn, own: CellStyle): boolean {
  return (
    (column.cellStyle !== undefined && !own.ignoresColumn) ||
    (column.numberFormat !== undefined && own.numberFormat === undefined)
  );
}

/**
 * The look of a cell of `column` with the style `own`; without one, of a cell that has no style.
 * It is `own` itself where the column adds nothing. {@link CellLooks} is for many cells.
 */
export function cellLook(column: StyledColumn | undefined, own: CellStyle = NO_STYLE): CellStyle {
  if (column === undefined || !shows_through(column, own)) return own;

  const look = own.ignoresColumn ? { ...own } : { ...column.cellStyle, ...own };
  look.numberFormat = own.numberFormat ?? column.numberFormat;
  return look;
}

/** The looks of many cells, for one frame or scan. Cells share few styles, so each is made once. */
export class CellLooks {
  readonly #by_column = new Map<StyledColumn, Map<CellStyle, CellStyle>>();

  of(column: StyledColumn | undefined, own: CellStyle = NO_STYLE): CellStyle {
    if (column === undefined || !shows_through(column, own)) return own;

    let looks = this.#by_column.get(column);
    if (looks === undefined) {
      looks = new Map();
      this.#by_column.set(column, looks);
    }

    let look = looks.get(own);
    if (look === undefined) {
      look = cellLook(column, own);
      looks.set(own, look);
    }
    return look;
  }
}

/** Whether cells with the same style look the same in both columns. */
export function columnsLookAlike(left: StyledColumn, right: StyledColumn): boolean {
  return left.cellStyle === right.cellStyle && left.numberFormat === right.numberFormat;
}
