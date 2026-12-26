import type { Range, SheetSnapshot } from "@sheetwrite/core";
import { columnsThatFit, rowsThatFit } from "@sheetwrite/core/codec";

import { areaA1 } from "./cell-reference.js";
import { extendSheet } from "./reader-workbook.js";
import { boundedErrorText, emitWarning, type XlsxCodecContext } from "./resources.js";

/** Rows and columns from A1. */
export interface SheetRoom {
  readonly rows: number;
  readonly columns: number;
}

/** A rule, a list, a link or a lock. With `range`, `ranges` are further areas after it. */
interface Placed {
  range?: Range;
  ranges?: Range[];
}

export const NO_ROOM: SheetRoom = { rows: 0, columns: 0 };

export function roomFor(one: SheetRoom, other: SheetRoom): SheetRoom {
  return {
    rows: Math.max(one.rows, other.rows),
    columns: Math.max(one.columns, other.columns),
  };
}

export const isPossible = ({ rows, columns }: SheetRoom): boolean =>
  columns <= columnsThatFit(rows);

const areas_of = ({ range, ranges = [] }: Placed): Range[] => (range ? [range, ...ranges] : ranges);

function room_of(all: readonly Placed[]): SheetRoom {
  let room = NO_ROOM;
  for (const placed of all) {
    for (const { end } of areas_of(placed)) {
      room = roomFor(room, { rows: end.row + 1, columns: end.col + 1 });
    }
  }
  return room;
}

/** `room` with as much of `wanted` as a sheet can have. */
function room_within(room: SheetRoom, wanted: SheetRoom, { limits }: XlsxCodecContext): SheetRoom {
  const { rows, columns } = roomFor(room, wanted);
  const fitting_columns = Math.max(room.columns, Math.min(columns, columnsThatFit(rows)));
  const fitting_rows = Math.min(rows, rowsThatFit(fitting_columns, limits));
  return { rows: Math.max(room.rows, fitting_rows), columns: fitting_columns };
}

/**
 * The part of each that lies in `room`. The formulas of a rule belong to the first cell of its
 * `range`, so a rule that starts past the room is left out.
 */
function within_room<Kind extends Placed>(
  all: readonly Kind[],
  { rows, columns }: SheetRoom,
): Kind[] {
  const is_whole = ({ end }: Range) => end.row < rows && end.col < columns;
  const starts_inside = ({ start }: Range) => start.row < rows && start.col < columns;
  const cut = (area: Range): Range => ({
    ...area,
    end: { row: Math.min(area.end.row, rows - 1), col: Math.min(area.end.col, columns - 1) },
  });

  return all.flatMap((placed) => {
    if (areas_of(placed).every(is_whole)) return [placed];
    if (placed.range && !starts_inside(placed.range)) return [];

    const kept = { ...placed };
    if (placed.range) kept.range = cut(placed.range);
    if (placed.ranges) kept.ranges = placed.ranges.filter(starts_inside).map(cut);
    if (kept.ranges?.length === 0) delete kept.ranges;
    return areas_of(kept).length > 0 ? [kept] : [];
  });
}

/**
 * The sizes of the sheets while a file is read. A sheet of all Excel's rows has fewer columns
 * than Excel's, and programs name the last row or column for a size or a format alone. So lines
 * without content give way, and no step after {@link fit} meets a sheet that is too large.
 */
export class SheetRooms {
  /** What each sheet can't do without. */
  readonly #held = new Map<SheetSnapshot, SheetRoom>();
  readonly #context: XlsxCodecContext;

  constructor(context: XlsxCodecContext) {
    this.#context = context;
  }

  hold(sheet: SheetSnapshot, room: SheetRoom): void {
    this.#held.set(sheet, roomFor(this.#held.get(sheet) ?? NO_ROOM, room));
  }

  /** Grows `sheet` to a cell that something outside it names, so the cell has to stay. */
  readonly extend = (sheet: SheetSnapshot, row: number, col: number): void => {
    extendSheet(sheet, row, col);
    this.hold(sheet, { rows: row + 1, columns: col + 1 });
    this.fit(sheet);
  };

  /** Takes back the lines of `sheet` that it has no room for. */
  fit(sheet: SheetSnapshot): void {
    const size = { rows: sheet.rowCount, columns: sheet.columns.length };
    if (!isPossible(size)) this.#cut(sheet, size, this.#context);
  }

  #cut(sheet: SheetSnapshot, size: SheetRoom, context: XlsxCodecContext): void {
    const locks = sheet.protectedRanges ?? [];
    const formats = sheet.conditionalFormats ?? [];
    const validations = sheet.validationRules ?? [];
    const links = sheet.hyperlinks ?? [];

    let room = roomFor(this.#held.get(sheet) ?? NO_ROOM, room_of_view(sheet));
    // A lost width is only ugly, a lost rule lets wrong values in, and a lost lock anybody.
    for (const wanted of [
      room_of(locks),
      room_of([...formats, ...validations, ...links]),
      { rows: 0, columns: size.columns },
      { rows: size.rows, columns: 0 },
    ]) {
      room = room_within(room, wanted, context);
    }

    const { rows, columns } = room;
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The sheet has room for ${rows} rows and ${columns} columns. Sizes, formats and rules of empty cells after them were left out`,
      sheet: sheet.name,
    });
    warn_of_cut_locks(sheet, room, context);

    const kept_formats = within_room(formats, room);
    const kept_validations = within_room(validations, room);
    for (const [code, lost] of [
      ["format-loss", formats.length - kept_formats.length],
      ["validation-loss", validations.length - kept_validations.length],
    ] as const) {
      if (lost === 0) continue;
      emitWarning(context, {
        code,
        message: `${lost} rules were left out, also for their other cells, because their first cell lies after row ${rows} or column ${columns}`,
        sheet: sheet.name,
      });
    }

    if (sheet.protectedRanges) sheet.protectedRanges = within_room(locks, room);
    if (sheet.conditionalFormats) sheet.conditionalFormats = kept_formats;
    if (sheet.validationRules) sheet.validationRules = kept_validations;
    if (sheet.hyperlinks) sheet.hyperlinks = within_room(links, room);
    if (sheet.autoFilter) [sheet.autoFilter] = within_room([sheet.autoFilter], room);
    if (sheet.rowMeta) sheet.rowMeta = sheet.rowMeta.filter(([row]) => row < rows);
    if (sheet.rowGroups) {
      sheet.rowGroups = sheet.rowGroups
        .filter(({ start }) => start < rows)
        .map((group) => ({ ...group, end: Math.min(group.end, rows - 1) }));
    }
    for (const block of sheet.cells) {
      block.rowCount = Math.min(block.rowCount, rows - block.startRow);
      block.colCount = Math.min(block.colCount, columns - block.startCol);
    }
    sheet.rowCount = Math.min(size.rows, rows);
    sheet.columns.length = Math.min(size.columns, columns);
  }
}

/** The lines that the sheet's filter and sort keys need. */
function room_of_view({ autoFilter: filter, filters, sortKeys: keys }: SheetSnapshot): SheetRoom {
  const last_column = Math.max(
    filter?.range.start.col ?? -1,
    ...(filters ?? []).map(([col]) => col),
    ...(keys ?? []).map(({ col }) => col),
  );
  return { rows: (filter?.range.start.row ?? -1) + 1, columns: last_column + 1 };
}

function warn_of_cut_locks(
  { name, protectedRanges: locks = [] }: SheetSnapshot,
  { rows, columns }: SheetRoom,
  context: XlsxCodecContext,
): void {
  const is_cut = ({ end }: Range) => end.row >= rows || end.col >= columns;
  const cut = locks
    .filter(({ ranges }) => ranges.some(is_cut))
    .map(({ label, id, ranges }) => `${label ?? id} (${ranges.map(areaA1).join(", ")})`);
  if (cut.length === 0) return;

  const past = `past row ${rows} or column ${columns}`;
  emitWarning(context, {
    code: "invalid-metadata",
    message: boundedErrorText(
      `These areas are no longer protected ${past}, where the sheet has no room for cells: ${cut.join("; ")}`,
    ),
    sheet: name,
    lost: boundedErrorText(`Protection ${past}: ${cut.join("; ")}`),
  });
}
