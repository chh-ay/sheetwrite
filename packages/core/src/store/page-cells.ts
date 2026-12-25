// The cells of the host's data, out of the forms it may pass them in.

import { REFERENCE_VALUE_REFUSED } from "../document-protocol.js";
import { errorMessage } from "../error-text.js";
import { SheetwriteError } from "../errors.js";
import { hostColumnType, HostTexts, type HostValue } from "../host-data.js";
import { UnreadTexts } from "../load-problems.js";
import type { CellValue, Column } from "../types/cell.js";
import type { DataCell, DataColumnTypes, DataSourceColumnBand, RowData } from "../types/data.js";
import type { Style } from "../types/style.js";

/** Whether a data cell is the `{ value, style }` form rather than a bare value. */
function is_styled(cell: DataCell | undefined): cell is { value: CellValue; style?: Style } {
  return cell !== null && typeof cell === "object" && !("kind" in cell) && "value" in cell;
}

/** The value of a data cell, out of its `{ value, style }` and `{ kind: "literal" }` forms. */
export function hostValue(cell: DataCell | undefined): HostValue {
  const value = is_styled(cell) ? cell.value : cell;
  if (value === null || typeof value !== "object") return value;
  if (value.kind === "literal") return value.value;

  // Host data is untyped at run time, and an unknown kind would load as a blank cell.
  if ((value.kind as string) === "ref") {
    throw new SheetwriteError(
      "invalid-argument",
      "store",
      errorMessage("store-reference-value-refused", `Sheetwrite: ${REFERENCE_VALUE_REFUSED}`),
    );
  }

  return value;
}

/** A cell of a page: `offset` counts the page's cells row by row. */
export interface PageCell {
  readonly offset: number;
  value: CellValue;
  readonly style?: Style;
}

/** The first `rowCount` of `rows`, with the columns of `bands`, which start at `start`. */
export interface PageRows {
  readonly start: number;
  readonly bands: readonly DataSourceColumnBand[];
  readonly rows: readonly RowData[];
  readonly rowCount: number;
  readonly columnTypes: DataColumnTypes | undefined;
}

/**
 * The cells of a page, except those that `keeps` names. Each column's texts are
 * read at once; `report` hears of the ones that don't fit it.
 */
export function readPageCells(
  columns: readonly Column[],
  { start, bands, rows, rowCount, columnTypes: column_types }: PageRows,
  keeps: (row: number, col: number) => boolean,
  report: (col: number, unread: UnreadTexts) => void,
): PageCell[] {
  const block_start = bands[0]!.start;
  const block_width = bands[bands.length - 1]!.end - block_start;
  const page_columns = bands.flatMap((band) =>
    columns.slice(band.start, band.end).map((column, index) => {
      const type = hostColumnType(column_types, column.key);
      return { col: band.start + index, column, type, texts: new HostTexts(type) };
    }),
  );

  const cells: PageCell[] = [];
  for (let offset = 0; offset < rowCount; offset++) {
    const row = rows[offset]!;
    for (const { col, column, texts } of page_columns) {
      if (keeps(start + offset, col)) continue;

      const cell = row[column.key];
      const given = hostValue(cell);
      const value = typeof given === "string" ? texts.add(cells.length, given) : given;
      cells.push({
        offset: offset * block_width + col - block_start,
        value:
          value && typeof value === "object" ? value : { kind: "literal", value: value ?? null },
        style: is_styled(cell) ? cell.style : undefined,
      });
    }
  }

  for (const { col, type, texts } of page_columns) {
    const unread = new UnreadTexts(type, start, start + rowCount);
    texts.read((index, value) => {
      const cell = cells[index]!;
      cell.value = { kind: "literal", value };
      unread.note(value, start + Math.floor(cell.offset / block_width));
    });
    report(col, unread);
  }

  return cells;
}
