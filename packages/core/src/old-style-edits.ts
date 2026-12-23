// Edits of cell formats that a version up to 0.8 recorded, in today's form. Such a format
// lay over that of its column, and an edit doesn't say what its column looks like. So
// each cell loses its format first and then gets the old one as a change of what it shows.

import { cellStyleOfOld, changeOfOldStyle, isOldStyle } from "./old-styles.js";
import { ownValue } from "./plain-data.js";
import { decodeRestoreBlockPayload } from "./restore-block-codec.js";
import { normalizedRange } from "./store/ranges.js";
import type { Range } from "./types/coordinates.js";
import type { DocumentOp, PackedCellBlock, SnapshotCell } from "./types/document.js";
import type { Style } from "./types/style.js";

type Operation<Name extends DocumentOp["op"]> = Extract<DocumentOp, { op: Name }>;

/** Cells beside each other, on the rows from `r0` to `r1`, that had the same format. */
interface Area {
  readonly c0: number;
  readonly c1: number;
  readonly r0: number;
  r1: number;
  readonly style: unknown;
  readonly key: string;
}

/** The areas of a block with `cols` columns, where `style_at` gives each cell's old format. */
function areas_of(rows: number, cols: number, style_at: (offset: number) => unknown): Area[] {
  const areas: Area[] = [];
  let above = new Map<string, Area>();

  for (let row = 0; row < rows; row += 1) {
    const here = new Map<string, Area>();
    for (let col = 0; col < cols;) {
      const start = col;
      const style = style_at(row * cols + col);
      const text = isOldStyle(style) ? JSON.stringify(style) : "";
      do col += 1;
      while (
        col < cols &&
        (style_at(row * cols + col) === style ||
          (text !== "" && JSON.stringify(style_at(row * cols + col)) === text))
      );
      if (text === "") continue;

      const key = `${start}:${col}:${text}`;
      const area = above.get(key) ?? { c0: start, c1: col - 1, r0: row, r1: row, style, key };
      if (area.r0 === row) areas.push(area);
      area.r1 = row;
      here.set(key, area);
    }
    above = here;
  }
  return areas;
}

function formats_of(range: Range, areas: readonly Area[]): DocumentOp[] {
  const { sheet, start } = normalizedRange(range);

  return areas.flatMap(({ r0, r1, c0, c1, style }): DocumentOp[] => {
    const area = {
      sheet,
      start: { row: start.row + r0, col: start.col + c0 },
      end: { row: start.row + r1, col: start.col + c1 },
    };
    // Such a cell showed nothing of its column, so its format is whole already.
    const whole = isOldStyle(style) && ownValue(style, "ignoresColumn") === true;
    const change = (whole ? cellStyleOfOld(style, undefined) : changeOfOldStyle(style)) as Style;
    return [
      { op: "setRangeStyle", range: area, style: null },
      { op: "setRangeStyle", range: area, style: change },
    ];
  });
}

function set_of(operation: Operation<"set">): DocumentOp[] {
  if (!isOldStyle(operation.style)) return [operation];

  const { style, ...kept } = operation;
  const { sheet, row, col } = operation.addr;
  const range = { sheet, start: { row, col }, end: { row, col } };
  return [
    kept,
    ...formats_of(
      range,
      areas_of(1, 1, () => style),
    ),
  ];
}

function set_range_of(operation: Operation<"setRange">): DocumentOp[] {
  if (!operation.cells.some(({ style }) => isOldStyle(style))) return [operation];

  const { start, end } = normalizedRange(operation.range);
  const cols = end.col - start.col + 1;
  const styles = new Map<number, unknown>();
  const cells = operation.cells.map((cell): SnapshotCell => {
    if (!isOldStyle(cell.style)) return cell;

    const { style, ...kept } = cell;
    styles.set(cell.rowOffset * cols + cell.colOffset, style);
    return kept;
  });
  const areas = areas_of(end.row - start.row + 1, cols, (offset) => styles.get(offset));
  return [{ ...operation, cells }, ...formats_of(operation.range, areas)];
}

function block_of(range: Range, block: PackedCellBlock): DocumentOp[] | undefined {
  const { styleTable: table, styleIds: ids } = block;
  if (table === undefined || ids === undefined || !table.some(isOldStyle)) return undefined;

  // The other formats stay in the block: `{}` was a cell without one.
  const today = table.map((style) =>
    isOldStyle(style) || Object.keys(style ?? {}).length === 0 ? null : style,
  );
  const areas = areas_of(block.rowCount, block.colCount, (offset) => table[ids[offset]!]);
  const cells: DocumentOp = { op: "setBlock", range, block: { ...block, styleTable: today } };
  return [cells, ...formats_of(range, areas)];
}

/** Only for the operations of a parsed file or message; the result is checked afterwards. */
export function styleEditsOfOld(operation: DocumentOp): DocumentOp[] {
  switch (operation.op) {
    case "set":
      return set_of(operation);
    case "setRange":
      return set_range_of(operation);
    case "setBlock":
      return block_of(operation.range, operation.block) ?? [operation];
    case "restoreBlock":
      return block_of(operation.range, decodeRestoreBlockPayload(operation)) ?? [operation];
    case "setRangeStyle":
      return isOldStyle(operation.style)
        ? [{ ...operation, style: changeOfOldStyle(operation.style) as Style }]
        : [operation];
    default:
      return [operation];
  }
}
