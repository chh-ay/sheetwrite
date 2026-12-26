// Really wanted: no patches. Each action of the grid names its edit, and `await workbook.edit(…)`
// makes the list.

import { packCellBlock } from "@sheetwrite/wasm";

import { cellA1, colToA1, rangeA1 } from "../a1.js";
import type { CellValue } from "../types/cell.js";
import type { CellAddress, Range, SheetId } from "../types/coordinates.js";
import type { DocumentOp, PackedCellBlock, SnapshotCell, SortKey } from "../types/document.js";
import type { Style } from "../types/style.js";
import { linkObject, mergeArea, protectedRangeObject } from "./object-changes.js";
import { normalizedRange } from "./ranges.js";
import { slopValidationRule } from "./validation-rules.slop.js";
import {
  ERROR_SENTINELS,
  KIND_BOOL,
  KIND_EMPTY,
  KIND_ERROR,
  KIND_NUMBER,
  KIND_STRING,
} from "./wire-tags.js";

type SlopCell = string | number | boolean | null | { formula: string } | { error: string };

/** The part of `crates/document/src/edits/edit.rs` that patches need. */
export type SlopEdit =
  | {
      action: "writeCells";
      target: string;
      /** A block is named by its place in the list that goes beside the edits. */
      values: SlopCell | { block: number };
      /** Each cell of the block names one of them. `null` is no format of its own. */
      styles?: (Style | null)[];
    }
  | { action: "clearCells"; target: string; parts: ("content" | "styles")[] }
  | { action: "setCellStyle"; target: string; style: Style }
  | { action: "insertCells"; target: string; shift?: "down" | "right" }
  | { action: "deleteCells"; target: string; shift?: "up" | "left" }
  | {
      action: "moveCells";
      source: string;
      startCell: string;
      destinationMode?: "replace" | "insert";
    }
  | { action: "sortRows"; target: string; keys: SlopSortKey[]; hasHeaderRow: boolean }
  | { action: "mergeCells"; target: string }
  | SlopObjectEdit
  | { action: "removeObject"; sheetName?: string; type: SlopObjectType; id: string };

interface SlopObjectEdit {
  action: "setObject";
  sheetName?: string;
  type: SlopObjectType;
  /** A new object has none: the workbook gives it one. */
  id?: string;
  /** Of an object that is there, only what changes. `null` takes a field away. */
  object: Record<string, unknown>;
}

export type SlopObjectType = "note" | "link" | "merge" | "protectedRange" | "validationRule";

/** An object as the engine writes it. */
export interface SlopHeldObject {
  readonly id: string;
  readonly cell?: string;
  readonly area?: string;
}

interface SlopSortKey {
  column: string;
  by: { value: { customList?: readonly string[] } };
  isDescending: boolean;
}

/** The work that brings the edit. */
export type SlopSubject =
  | "charts"
  | "columns and rows"
  | "linked workbooks"
  | "conditional formats"
  | "pictures"
  | "pivots, slicers and dashboards"
  | "saved queries"
  | "sheets and settings"
  | "tables and names"
  | "the data model"
  | "the size of a sheet";

interface SlopEdits {
  readonly edits: SlopEdit[];
  /** What no edit says yet. It goes from this type with the switch. */
  readonly waitsFor?: SlopSubject;
  /** Why no edit will ever say it. */
  readonly refused?: string;
}

type PatchOf<Kind extends DocumentOp["op"]> = Extract<DocumentOp, { op: Kind }>;
type Translation<Kind extends DocumentOp["op"]> = (
  patch: PatchOf<Kind>,
  sheets: SheetNames,
  /** Where a translation puts the blocks that its edits name. */
  blocks: Uint8Array[],
  objects: SlopObjects,
) => SlopEdits;

const waits = (waitsFor: SlopSubject) => (): SlopEdits => ({ edits: [], waitsFor });
const ready = (...edits: SlopEdit[]): SlopEdits => ({ edits });

/** Names as they are when an edit of the list is made: an earlier one can change them. */
class SheetNames {
  private readonly names: Map<SheetId, string>;

  constructor(sheets: readonly { readonly id: SheetId; readonly name: string }[]) {
    this.names = new Map(sheets.map(({ id, name }) => [id, name]));
  }

  set(sheet: SheetId, name: string): void {
    this.names.set(sheet, name);
  }

  nameOf(sheet: SheetId): string {
    const name = this.names.get(sheet);
    if (name === undefined) throw new Error(`There is no sheet "${sheet}"`);

    return name;
  }

  at(sheet: SheetId, place: string): string {
    return `'${this.nameOf(sheet).replaceAll("'", "''")}'!${place}`;
  }

  range({ sheet, start, end }: Range): string {
    return this.at(sheet, rangeA1(start, end));
  }

  cell({ sheet, row, col }: CellAddress): string {
    return this.at(sheet, rangeA1({ row, col }, { row, col }));
  }

  rows(sheet: SheetId, first: number, count: number): string {
    return this.at(sheet, `${first + 1}:${first + count}`);
  }

  columns(sheet: SheetId, first: number, count: number): string {
    return this.at(sheet, `${colToA1(first)}:${colToA1(first + count - 1)}`);
  }
}

/** An object in the answer to an edit. */
type SlopChangedObject = { readonly type: string; readonly sheetId?: SheetId } & (
  | { readonly put: { readonly id: string } }
  | { readonly remove: string }
);

interface NewObject {
  readonly type: SlopObjectType;
  readonly sheet: SheetId;
  /** What the patch calls it. Notes and merges are named by their place instead. */
  readonly patch_id: string;
  readonly ids_before: ReadonlySet<string>;
}

// Really wanted: nothing. The workbook gives each new object its id, and the grid reads it from the
// answer. Until then an app chooses ids, and this keeps which one became which.
export class SlopObjects {
  private readonly ids = new Map<string, string>();
  private made: NewObject[] = [];
  private have_cells_moved = false;

  /** `held` gives the objects of a type on a sheet as they are now. */
  constructor(
    private readonly held: (sheet: SheetId, type: SlopObjectType) => readonly SlopHeldObject[],
  ) {}

  /** A list starts from what the workbook holds now. */
  startList(): void {
    this.made = [];
    this.have_cells_moved = false;
  }

  cellsMoved(): void {
    this.have_cells_moved = true;
  }

  withId(sheet: SheetId, type: SlopObjectType, patch_id: string): string | undefined {
    const id = this.ids.get(`${type} ${sheet} ${patch_id}`) ?? patch_id;
    return this.held(sheet, type).find((object) => object.id === id)?.id;
  }

  at(sheet: SheetId, type: "note" | "merge", place: string): string | undefined {
    if (this.have_cells_moved) {
      throw new Error("A list names a note or merge by its place after cells have moved");
    }
    return this.held(sheet, type).find(({ cell, area }) => (cell ?? area) === place)?.id;
  }

  willMake(sheet: SheetId, type: SlopObjectType, patch_id: string): void {
    if (this.made.some((one) => one.type === type && one.patch_id === patch_id)) {
      throw new Error("A list makes the same object twice");
    }
    const ids_before = new Set(this.held(sheet, type).map(({ id }) => id));
    this.made.push({ type, sheet, patch_id, ids_before });
  }

  /** Takes the `changedObjects` of the answer to the list. New ids count up in its order. */
  readAnswer(changed: readonly SlopChangedObject[]): void {
    const taken = new Set<string>();
    for (const { type, sheet, patch_id, ids_before } of this.made) {
      const ids = changed.flatMap((change) =>
        "put" in change && change.type === type && change.sheetId === sheet ? [change.put.id] : [],
      );
      const id = ids.toSorted().find((one) => !ids_before.has(one) && !taken.has(one));
      if (id === undefined) continue;

      taken.add(id);
      this.ids.set(`${type} ${sheet} ${patch_id}`, id);
    }
  }
}

interface AskedSort {
  readonly range: Range;
  readonly keys: readonly SortKey[];
  readonly hasHeader: boolean;
}

const asked_sorts = new WeakMap<DocumentOp, AskedSort>();

// Really wanted: sortRows from the grid. A patch holds the new order and no longer says by what.
export function slopRememberSort(patch: PatchOf<"permuteRows">, sort: AskedSort): void {
  asked_sorts.set(patch, sort);
}

function cell_of(value: CellValue): SlopCell {
  if (value.kind === "formula") return { formula: value.src };
  if (value.kind === "error") return { error: value.error };

  return value.value;
}

/** A patch counts its cells row by row, and the engine's block column by column. */
function packed({ rowCount: rows, colCount: cols, ...block }: PackedCellBlock): Uint8Array {
  const count = rows * cols;
  const kinds = new Uint8Array(count);
  const numbers = new Float64Array(count);
  const styles = new Uint32Array(count);
  const texts = new Array<string | undefined>(count).fill(undefined);
  const place_of = (offset: number) => (offset % cols) * rows + Math.floor(offset / cols);
  for (let col = 0; col < cols; col++) {
    for (let row = 0; row < rows; row++) {
      const offset = row * cols + col;
      const place = col * rows + row;
      const value = block.values[offset] ?? null;
      if (typeof value === "number") {
        kinds[place] = KIND_NUMBER;
        numbers[place] = value;
      } else if (typeof value === "string") {
        kinds[place] = KIND_STRING;
        texts[place] = value;
      } else if (value !== null) {
        kinds[place] = KIND_BOOL;
        numbers[place] = Number(value);
      }
      styles[place] = block.styleIds?.[offset] ?? 0;
    }
  }
  for (const [offset, error] of block.errors ?? []) {
    kinds[place_of(offset)] = KIND_ERROR;
    numbers[place_of(offset)] = ERROR_SENTINELS.indexOf(error);
  }

  const formulas = block.formulas ?? [];
  // The value beside a formula is what it showed.
  for (const [offset] of formulas) kinds[place_of(offset)] = KIND_EMPTY;
  return packCellBlock({
    rows,
    cols,
    kinds,
    numbers,
    texts,
    styles,
    formulaOffsets: Uint32Array.from(formulas, ([offset]) => place_of(offset)),
    formulaSources: formulas.map(([, source]) => source),
  });
}

function block_edit(target: string, block: PackedCellBlock, blocks: Uint8Array[]): SlopEdit {
  const { styleIds, styleTable = [] } = block;
  const values = { block: blocks.push(packed(block)) - 1 };

  // Without styles, a patch takes away the ones that the cells had.
  const styles = styleIds === undefined ? [null] : styleTable;
  return { action: "writeCells", target, values, styles };
}

/** Cells row by row as one block, of `cols` columns. */
function block_of(
  cells: readonly { value: CellValue; style?: Style | null }[],
  cols: number,
): PackedCellBlock {
  const styleTable: (Style | null)[] = [null];
  const places = new Map<Style, number>();
  const block = {
    rowCount: cells.length / cols,
    colCount: cols,
    values: cells.map(({ value }) => (value.kind === "literal" ? value.value : null)),
    formulas: cells.flatMap(({ value }, offset): [number, string][] =>
      value.kind === "formula" ? [[offset, value.src]] : [],
    ),
    errors: cells.flatMap(({ value }, offset) =>
      value.kind === "error" ? [[offset, value.error] satisfies [number, string]] : [],
    ),
    styleIds: cells.map(({ style }) => {
      if (!style) return 0;

      const place = places.get(style) ?? styleTable.push(style) - 1;
      places.set(style, place);
      return place;
    }),
  };
  return { ...block, styleTable };
}

/** Cells of a `setRange` in one piece when it names them all, else in runs along the rows. */
function runs_of(cells: readonly SnapshotCell[], cell_count: number): SnapshotCell[][] {
  const sorted = cells.toSorted(
    (one, other) => one.rowOffset - other.rowOffset || one.colOffset - other.colOffset,
  );
  if (sorted.length === cell_count) return [sorted];

  const runs: SnapshotCell[][] = [];
  let run: SnapshotCell[] = [];
  let before: SnapshotCell | undefined;
  for (const cell of sorted) {
    const continues =
      before?.rowOffset === cell.rowOffset && before.colOffset + 1 === cell.colOffset;
    if (!continues) {
      run = [];
      runs.push(run);
    }
    run.push(cell);
    before = cell;
  }
  return runs;
}

function moved_lines(
  { sheet, from, count, to }: PatchOf<"moveRows" | "moveColumns">,
  place: (sheet: SheetId, first: number, count: number) => string,
  startOf: (line: number) => CellAddress,
  sheets: SheetNames,
): SlopEdits {
  // `to` counts without the moved lines. The edit names the line that they go before.
  const before = to > from ? to + count : to;

  return ready({
    action: "moveCells",
    source: place(sheet, from, count),
    startCell: sheets.cell(startOf(before)),
    destinationMode: "insert",
  });
}

/** Cells pushed down or right leave blank ones. Cells pulled up or left close what was deleted. */
function shifted_cells(range: Range, to: CellAddress, sheets: SheetNames): SlopEdits {
  const { sheet, start, end } = normalizedRange(range);
  const is_down = to.row !== start.row;
  const [first, last] = is_down ? [start.row, to.row] : [start.col, to.col];
  const opened = { from: Math.min(first, last), until: Math.max(first, last) - 1 };
  const target = sheets.range({
    sheet,
    start: is_down ? { row: opened.from, col: start.col } : { row: start.row, col: opened.from },
    end: is_down ? { row: opened.until, col: end.col } : { row: end.row, col: opened.until },
  });

  if (last > first)
    return ready({ action: "insertCells", target, shift: is_down ? "down" : "right" });
  return ready({ action: "deleteCells", target, shift: is_down ? "up" : "left" });
}

/** A patch holds a whole object, so a field that it leaves out goes. */
function put_with_id(
  sheet: SheetId,
  type: "link" | "protectedRange" | "validationRule",
  { id: patch_id, ...fields }: { readonly id: string; readonly [field: string]: unknown },
  left_out: Record<string, null>,
  sheets: SheetNames,
  objects: SlopObjects,
): SlopEdits {
  const id = objects.withId(sheet, type, patch_id);
  const sheetName = sheets.nameOf(sheet);
  if (id !== undefined) {
    return ready({
      action: "setObject",
      sheetName,
      type,
      id,
      object: { ...left_out, ...fields },
    });
  }

  objects.willMake(sheet, type, patch_id);
  return ready({ action: "setObject", sheetName, type, object: fields });
}

/** Without an id there is nothing to remove, and today's patch is refused for it. */
function removed(
  sheet: SheetId,
  type: SlopObjectType,
  id: string | undefined,
  sheets: SheetNames,
): SlopEdits {
  if (id === undefined) return { edits: [], refused: "There is no such object." };

  return ready({ action: "removeObject", sheetName: sheets.nameOf(sheet), type, id });
}

const TRANSLATIONS: { readonly [Kind in DocumentOp["op"]]: Translation<Kind> } = {
  // Really wanted: enterText for typing, writeCells from an app.
  set: ({ addr, value, style }, sheets, blocks) => {
    const target = sheets.cell(addr);

    return ready(
      style === undefined
        ? { action: "writeCells", target, values: cell_of(value) }
        : block_edit(target, block_of([{ value, style }], 1), blocks),
    );
  },

  // Really wanted: writeCells with a block, and `styles`; copyCells and fillCells for cells of this
  // workbook.
  setRange: ({ range, cells }, sheets, blocks) => {
    const { sheet, start, end } = normalizedRange(range);
    const cols = end.col - start.col + 1;
    const cell_count = cols * (end.row - start.row + 1);
    const edits = runs_of(cells, cell_count).flatMap((run) => {
      const [first] = run;
      if (first === undefined) return [];

      const block = block_of(run, run.length === cell_count ? cols : run.length);
      const from = { row: start.row + first.rowOffset, col: start.col + first.colOffset };
      const to = { row: from.row + block.rowCount - 1, col: from.col + block.colCount - 1 };
      return block_edit(sheets.range({ sheet, start: from, end: to }), block, blocks);
    });

    return ready(...edits);
  },

  // Really wanted: writeCells with a block, and `styles`; copyCells and fillCells for cells of this
  // workbook.
  setBlock: ({ range, block }, sheets, blocks) =>
    ready(block_edit(sheets.range(normalizedRange(range)), block, blocks)),

  // Really wanted: nothing. Workbook::undo brings cells back, and other people send changes.
  restoreBlock: () => {
    throw new Error("restoreBlock is no edit of a person");
  },

  // Really wanted: setCellStyle, or clearCells with `styles`.
  setRangeStyle: ({ range, style }, sheets) => {
    const target = sheets.range(normalizedRange(range));

    return ready(
      style === null
        ? { action: "clearCells", target, parts: ["styles"] }
        : { action: "setCellStyle", target, style },
    );
  },

  // Really wanted: clearCells.
  clearRange: ({ range, contents = true, style = true }, sheets) => {
    if (!contents && !style) return ready();

    return ready({
      action: "clearCells",
      target: sheets.range(normalizedRange(range)),
      parts: [...(contents ? (["content"] as const) : []), ...(style ? (["styles"] as const) : [])],
    });
  },

  // Really wanted: sortRows, from the grid's own call.
  permuteRows: (patch, sheets) => {
    const sort = asked_sorts.get(patch);
    if (sort === undefined) {
      return {
        edits: [],
        refused: "Rows can't be put in an order of your own. Sort them with sortRows.",
      };
    }

    const keys = sort.keys.map(({ col, ascending, customList }) => ({
      column: colToA1(col),
      by: { value: customList === undefined ? {} : { customList } },
      isDescending: !ascending,
    }));
    const target = sheets.range(normalizedRange(sort.range));
    return ready({ action: "sortRows", target, keys, hasHeaderRow: sort.hasHeader });
  },

  // Really wanted: moveCells; insertCells or deleteCells for a part of the lines.
  moveCells: ({ range, to, shift }, sheets) =>
    shift
      ? shifted_cells(range, to, sheets)
      : ready({
          action: "moveCells",
          source: sheets.range(normalizedRange(range)),
          startCell: sheets.cell(to),
        }),

  // Really wanted: insertCells with whole rows. Nothing for `atEnd`: a sheet makes room by itself.
  addRows: ({ sheet, at, count, atEnd }, sheets) =>
    atEnd
      ? { edits: [], waitsFor: "the size of a sheet" }
      : ready({ action: "insertCells", target: sheets.rows(sheet, at, count) }),

  // Really wanted: deleteCells with whole rows. Nothing for `atEnd`.
  removeRows: ({ sheet, at, count, atEnd }, sheets) =>
    atEnd
      ? { edits: [], waitsFor: "the size of a sheet" }
      : ready({ action: "deleteCells", target: sheets.rows(sheet, at, count) }),

  // Really wanted: insertCells with whole columns, and setColumnLayout for their widths and names.
  // Nothing for `atEnd`.
  addColumns: ({ sheet, at, columns, atEnd }, sheets) =>
    atEnd
      ? { edits: [], waitsFor: "the size of a sheet" }
      : {
          edits: [{ action: "insertCells", target: sheets.columns(sheet, at, columns.length) }],
          waitsFor: "columns and rows",
        },

  // Really wanted: deleteCells with whole columns. Nothing for `atEnd`.
  removeColumns: ({ sheet, at, count, atEnd }, sheets) =>
    atEnd
      ? { edits: [], waitsFor: "the size of a sheet" }
      : ready({ action: "deleteCells", target: sheets.columns(sheet, at, count) }),

  // Really wanted: moveCells with `insert`.
  moveRows: (patch, sheets) =>
    moved_lines(
      patch,
      (sheet, first, count) => sheets.rows(sheet, first, count),
      (row) => ({ sheet: patch.sheet, row, col: 0 }),
      sheets,
    ),

  // Really wanted: moveCells with `insert`.
  moveColumns: (patch, sheets) =>
    moved_lines(
      patch,
      (sheet, first, count) => sheets.columns(sheet, first, count),
      (col) => ({ sheet: patch.sheet, row: 0, col }),
      sheets,
    ),

  // Really wanted: setRowLayout over all rows that it is about.
  setRowMeta: waits("columns and rows"),
  // Really wanted: setColumnLayout for width, hidden, locale and name; setCellStyle on the whole
  // column for its format; the grid's own options for header, renderer and editor.
  setColumn: waits("columns and rows"),

  // Really wanted: addSheet, and an edit that copies a sheet.
  addSheet: ({ sheet }, sheets) => {
    sheets.set(sheet.id, sheet.name);
    return { edits: [], waitsFor: "sheets and settings" };
  },
  // Really wanted: removeSheet.
  removeSheet: waits("sheets and settings"),
  // Really wanted: updateSheetSettings.
  renameSheet: ({ sheet, name }, sheets) => {
    sheets.set(sheet, name);
    return { edits: [], waitsFor: "sheets and settings" };
  },
  // Really wanted: updateSheetSettings.
  moveSheet: waits("sheets and settings"),
  // Really wanted: updateSheetSettings.
  setSheetVisibility: waits("sheets and settings"),
  // Really wanted: updateSheetSettings for frozen lines, filters and the color of the tab;
  // setRowLayout for groups; setObject for conditional formats.
  setSheetMeta: waits("sheets and settings"),
  // Really wanted: updateWorkbookSettings.
  setCalculation: waits("sheets and settings"),

  // Really wanted: setObject with a linked workbook, setLinkedValues, breakLinks.
  setExternalLinks: waits("linked workbooks"),

  // Really wanted: mergeCells.
  addMerge: ({ sheet, merge }, sheets) =>
    ready({ action: "mergeCells", target: sheets.at(sheet, mergeArea(merge)) }),
  // Really wanted: removeObject.
  removeMerge: ({ sheet, merge }, sheets, _blocks, objects) =>
    removed(sheet, "merge", objects.at(sheet, "merge", mergeArea(merge)), sheets),
  // Really wanted: setObject with a note, or removeObject.
  setNote: ({ addr, text, visible }, sheets, _blocks, objects) => {
    const { sheet, row, col } = addr;
    const id = objects.at(sheet, "note", cellA1(row, col));
    if (!text) return removed(sheet, "note", id, sheets);

    const fields = {
      text: text.toWellFormed(),
      ...(visible === undefined ? {} : { shown: visible }),
    };
    const edit = { action: "setObject", sheetName: sheets.nameOf(sheet), type: "note" } as const;
    return ready(
      id === undefined
        ? { ...edit, object: { cell: cellA1(row, col), ...fields } }
        : { ...edit, id, object: fields },
    );
  },
  // Really wanted: setObject with a link.
  setHyperlink: ({ sheet, hyperlink }, sheets, _blocks, objects) =>
    put_with_id(sheet, "link", { ...linkObject(hyperlink) }, { label: null }, sheets, objects),
  // Really wanted: removeObject.
  removeHyperlink: ({ sheet, id }, sheets, _blocks, objects) =>
    removed(sheet, "link", objects.withId(sheet, "link", id), sheets),
  // Really wanted: setObject with a validation rule.
  setValidationRule: ({ sheet, rule }, sheets, _blocks, objects) => {
    const fields = { id: rule.id, ...slopValidationRule(rule) };
    return put_with_id(sheet, "validationRule", fields, {}, sheets, objects);
  },
  // Really wanted: removeObject.
  removeValidationRule: ({ sheet, id }, sheets, _blocks, objects) =>
    removed(sheet, "validationRule", objects.withId(sheet, "validationRule", id), sheets),
  // Really wanted: setObject with a protected range.
  setProtectedRange: ({ sheet, protectedRange }, sheets, _blocks, objects) => {
    const fields = { ...protectedRangeObject(protectedRange) };
    const left_out = { label: null, permission: null };
    return put_with_id(sheet, "protectedRange", fields, left_out, sheets, objects);
  },
  // Really wanted: removeObject.
  removeProtectedRange: ({ sheet, id }, sheets, _blocks, objects) =>
    removed(sheet, "protectedRange", objects.withId(sheet, "protectedRange", id), sheets),
  // Really wanted: nothing. Workbook::edit makes the marks itself.
  setSpillHolders: () => ready(),

  // Really wanted: createTable.
  addTable: waits("tables and names"),
  // Really wanted: setObject, resizeTable or setTableRows. Nothing for a sort: sortRows says it.
  updateTable: waits("tables and names"),
  // Really wanted: removeObject.
  removeTable: waits("tables and names"),
  // Really wanted: setObject with a name.
  setNamedRange: waits("tables and names"),
  // Really wanted: removeObject.
  removeNamedRange: waits("tables and names"),

  // Really wanted: setObject with a chart.
  setChart: waits("charts"),
  // Really wanted: removeObject.
  removeChart: waits("charts"),

  // Really wanted: nothing. The bytes of a picture are handed over beside the edits.
  addMedia: waits("pictures"),
  // Really wanted: setObject with a picture and its place in the drawing order.
  setPicture: waits("pictures"),
  // Really wanted: removeObject.
  removePicture: waits("pictures"),

  // Really wanted: setObject with a pivot.
  setPivot: waits("pivots, slicers and dashboards"),
  // Really wanted: removeObject.
  removePivot: waits("pivots, slicers and dashboards"),
  // Really wanted: setObject with a slicer or a timeline.
  setSlicer: waits("pivots, slicers and dashboards"),
  // Really wanted: removeObject.
  removeSlicer: waits("pivots, slicers and dashboards"),
  // Really wanted: setObject with a dashboard item.
  setDashboardItem: waits("pivots, slicers and dashboards"),
  // Really wanted: removeObject.
  removeDashboardItem: waits("pivots, slicers and dashboards"),

  // Really wanted: setObject with a relationship.
  setRelationship: waits("the data model"),
  // Really wanted: removeObject.
  removeRelationship: waits("the data model"),
  // Really wanted: setObject with a measure.
  setMeasure: waits("the data model"),
  // Really wanted: removeObject.
  removeMeasure: waits("the data model"),
  // Really wanted: setObject with a date table.
  setDateTable: waits("the data model"),
  // Really wanted: removeObject.
  removeDateTable: waits("the data model"),
  // Really wanted: setObject with a calculated column.
  setCalculatedColumn: waits("the data model"),
  // Really wanted: removeObject.
  removeCalculatedColumn: waits("the data model"),
  // Really wanted: setObject with a hierarchy.
  setHierarchy: waits("the data model"),
  // Really wanted: removeObject.
  removeHierarchy: waits("the data model"),

  // Really wanted: setObject with a saved query.
  setQuery: waits("saved queries"),
  // Really wanted: removeObject.
  removeQuery: waits("saved queries"),
};

const MOVES_CELLS: { readonly [Kind in DocumentOp["op"]]?: true } = {
  addColumns: true,
  addRows: true,
  moveCells: true,
  moveColumns: true,
  moveRows: true,
  permuteRows: true,
  removeColumns: true,
  removeRows: true,
};

function translated<Kind extends DocumentOp["op"]>(
  op: Kind,
  patch: PatchOf<Kind>,
  sheets: SheetNames,
  blocks: Uint8Array[],
  objects: SlopObjects,
): SlopEdits {
  return TRANSLATIONS[op](patch, sheets, blocks, objects);
}

/**
 * What a person's step says as edits, with the blocks that they name, the subjects that it still
 * waits for, and why it is refused.
 */
export function slopEditsOf(
  patches: readonly DocumentOp[],
  sheets: readonly { readonly id: SheetId; readonly name: string }[],
  objects: SlopObjects,
): { edits: SlopEdit[]; blocks: Uint8Array[]; waitsFor: SlopSubject[]; refused: string[] } {
  const names = new SheetNames(sheets);
  const blocks: Uint8Array[] = [];
  objects.startList();
  const all = patches.map((patch) => {
    const translation = translated(patch.op, patch, names, blocks, objects);
    if (MOVES_CELLS[patch.op]) objects.cellsMoved();
    return translation;
  });

  return {
    edits: all.flatMap(({ edits }) => edits),
    blocks,
    waitsFor: [...new Set(all.flatMap(({ waitsFor }) => waitsFor ?? []))],
    refused: all.flatMap(({ refused }) => refused ?? []),
  };
}
