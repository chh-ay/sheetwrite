import type { DocumentOp, Range } from "../../packages/core/src/types.js";
import type { Random } from "./random.js";
import type { Rect, SheetPart, Step } from "./types.js";

/** The rows and columns parts lie in, small enough that later edits meet them. */
const ROWS_USED = 16;
const COLS_USED = 8;
const PARTS_AT_START = 5;
const LATER_PART_CHANCE = 0.12;

function range_of(sheet: string, { row, col, rows, cols }: Rect): Range {
  return {
    sheet,
    start: { row, col },
    end: { row: row + rows - 1, col: col + cols - 1 },
  };
}

/** Whether a build keeps a link's and a protected range's cells as one range or as a list. */
export type CellsShape = "range" | "ranges";

/** An operation for the shape a build takes; the repository's own types know only one of them. */
function with_cells(shape: CellsShape, range: Range): { ranges: Range[] } {
  const cells: Partial<Record<CellsShape, Range | Range[]>> =
    shape === "range" ? { range } : { ranges: [range] };
  return cells as { ranges: Range[] };
}

/** The operations that give core's sheet the part. */
export function partOperations(sheet: string, part: SheetPart, shape: CellsShape): DocumentOp[] {
  switch (part.kind) {
    case "note":
      return [{ op: "setNote", addr: { sheet, row: part.row, col: part.col }, text: part.text }];
    case "merge": {
      const { start, end } = range_of(sheet, part.rect);
      const merge = { r0: start.row, c0: start.col, r1: end.row, c1: end.col };
      return [{ op: "addMerge", sheet, merge }];
    }
    case "row": {
      const { row, height, hidden } = part;
      return [{ op: "setRowMeta", sheet, row, meta: { height, hidden } }];
    }
    case "column":
      return [{ op: "setColumn", sheet, col: part.col, patch: { width: part.width } }];
    case "groups":
      return [{ op: "setSheetMeta", sheet, patch: { rowGroups: part.groups } }];
    case "filter": {
      const auto_filter = { range: range_of(sheet, part.rect) };
      const filters: [number, { kind: "nonEmpty" }][] = [[part.rect.col, { kind: "nonEmpty" }]];
      return [{ op: "setSheetMeta", sheet, patch: { autoFilter: auto_filter, filters } }];
    }
    case "viewSort": {
      const { col, ascending } = part;
      return [{ op: "setSheetMeta", sheet, patch: { sortKeys: [{ col, ascending }] } }];
    }
    case "rule": {
      const when = { kind: "greaterThan" as const, value: part.above };
      const rule = { range: range_of(sheet, part.rect), when, style: { font: { bold: true } } };
      return [{ op: "setSheetMeta", sheet, patch: { conditionalFormats: [rule] } }];
    }
    case "validation": {
      const condition = { kind: "list" as const, values: ["pen", 4] };
      const range = range_of(sheet, part.rect);
      return [
        { op: "setValidationRule", sheet, rule: { id: part.id, range, condition, policy: "warn" } },
      ];
    }
    case "link": {
      const target = { kind: "external" as const, url: "https://example.com/" };
      const hyperlink = {
        id: part.id,
        ...with_cells(shape, range_of(sheet, part.rect)),
        target,
      };
      return [{ op: "setHyperlink", sheet, hyperlink }];
    }
    case "protection": {
      const protected_range = {
        id: part.id,
        ...with_cells(shape, range_of(sheet, part.rect)),
      };
      return [{ op: "setProtectedRange", sheet, protectedRange: protected_range }];
    }
  }
}

function rect_in(random: Random, rows: number, cols: number): Rect {
  const row = random.between(0, rows - 1);
  const col = random.between(0, cols - 1);
  return {
    row,
    col,
    rows: random.between(1, Math.min(4, rows - row)),
    cols: random.between(1, Math.min(3, cols - col)),
  };
}

function part_for(random: Random, rows: number, cols: number, id: string): SheetPart {
  const rect = rect_in(random, Math.min(rows, ROWS_USED), Math.min(cols, COLS_USED));
  const { row, col } = rect;

  switch (random.pick(["note", "merge", "row", "column", "groups", "filter", "rule", "other"])) {
    case "note":
      return { kind: "note", row, col, text: `note ${id}` };
    case "merge":
      return { kind: "merge", rect };
    case "row":
      return random.chance(0.5)
        ? { kind: "row", row, height: random.pick([12, 40]) }
        : { kind: "row", row, hidden: true };
    case "column":
      return { kind: "column", col, width: random.pick([30, 140]) };
    case "groups":
      return {
        kind: "groups",
        groups: [{ start: row, end: row + rect.rows - 1, collapsed: random.chance(0.3) }],
      };
    case "filter":
      return { kind: "filter", rect: { ...rect, rows: Math.min(rows - row, rect.rows + 3) } };
    case "rule":
      return { kind: "rule", rect, above: random.between(0, 9) };
    default:
      return { kind: random.pick(["validation", "link", "protection"]), id, rect };
  }
}

/** The steps of a case, with sheets that carry notes, merges, filters and the rest. */
export function withParts(random: Random, steps: readonly Step[]): Step[] {
  const sheets: { rows: number; cols: number }[] = [];
  const result: Step[] = [];
  let made = 0;

  const add = (sheet: number) => {
    const size = sheets[sheet];
    if (!size) return;
    made += 1;
    const part = part_for(random, size.rows, size.cols, `part${made}`);
    result.push({ op: "part", sheet, part });
  };

  for (const step of steps) {
    result.push(step);

    if (step.op === "sheet") {
      sheets.push({ rows: step.rows, cols: step.cols });
      for (let count = 0; count < PARTS_AT_START; count++) add(sheets.length - 1);
    } else if (random.chance(LATER_PART_CHANCE)) {
      add(random.between(0, sheets.length - 1));
    }
  }

  return result;
}
