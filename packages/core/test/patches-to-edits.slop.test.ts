// The same random steps as today's patches and as edits of the workbook, with undo and redo. Both
// must end the same, except for KNOWN_DIFFERENCES. A failing story names its number: SEED=17
// STORIES=1 bun test patches-to-edits. It goes when the grid makes only edits.

import { beforeAll, expect, test } from "bun:test";

import type { CellStore } from "@sheetwrite/wasm";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { slopConditionalFormat } from "../src/store/conditional-formats.slop.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { rangeOf } from "../src/store/object-changes.js";
import {
  type SlopChangedObject,
  slopEditsOf,
  SlopHeld,
} from "../src/store/patches-to-edits.slop.js";
import { readRowRuns, type RowRun } from "../src/store/row-runs.slop.js";
import { slopValidationRule } from "../src/store/validation-rules.slop.js";
import type { ConditionalFormatPredicate, ConditionalFormatRule } from "../src/types/cell.js";
import type { MergeRange, Range } from "../src/types/coordinates.js";
import type { DataValidationCondition, DocumentOp, Sheet } from "../src/types/document.js";

const FIRST_SEED = Number(process.env.SEED ?? 1);
const STORIES = Number(process.env.STORIES ?? 600);
const STEPS = 7;
const ROWS = 12;
const COLUMNS = 8;
/** Smaller sheets leave too little room for the areas below. */
const LINES_MIN = 5;
const OBJECT_TYPES = ["note", "link", "merge", "protectedRange", "spillHolder"];

const EDIT_OPTIONS = JSON.stringify({
  onRefusedCell: "rejectBatch",
  permissions: [],
  ignoreValidation: false,
});
const UNDO_OPTIONS = JSON.stringify({ onRefusedCell: "skip", permissions: [] });

interface Step {
  readonly kind: string;
  readonly was_applied: boolean;
  readonly status: string;
  readonly codes: readonly string[];
  readonly traits: readonly Trait[];
}

type Trait =
  | "clears links"
  | "clears conditional formats"
  | "merges objects"
  | "merges across frozen lines"
  | "moves rules"
  | "sorts beside hidden or grouped rows";

/** Each names what was recorded in Excel or decided. "The new way does it so" is no reason. */
const KNOWN_DIFFERENCES: readonly { why: string; holds: (step: Step) => boolean }[] = [
  {
    why: "decided: whole rows and columns come, go and move beside closed cells",
    holds: ({ kind, was_applied, status }) =>
      /^(add|remove|move)(Rows|Columns)$/.test(kind) && !was_applied && status === "changed",
  },
  {
    why: "decided on Dec 26, 2026: a list of cells asks only for the locks of the cells it names",
    holds: ({ kind, was_applied, status }) =>
      kind === "setRange" && !was_applied && status === "changed",
  },
  {
    why: "decided: an undo leaves out what is closed, and today it is refused as a whole",
    holds: ({ kind, was_applied, status }) =>
      kind === "undo" && !was_applied && status === "changed",
  },
  {
    why: "recorded in Excel: cells that hold only a format aren't pushed off the sheet",
    holds: ({ kind, was_applied, codes }) =>
      kind === "pushCells" && was_applied && codes.includes("outside-sheet"),
  },
  {
    why: "recorded in Excel: a cut from another sheet doesn't land on closed cells",
    holds: ({ kind, was_applied, codes }) =>
      kind === "moveCells" && was_applied && codes.includes("protected"),
  },
  {
    why: "recorded in Excel: a merge takes in other merges, and covered cells lose notes and links",
    holds: ({ status, traits }) => status === "changed" && traits.includes("merges objects"),
  },
  {
    why: "recorded in Excel: cells merge across frozen lines",
    holds: ({ was_applied, status, traits }) =>
      !was_applied && status === "changed" && traits.includes("merges across frozen lines"),
  },
  {
    why: "recorded in Excel: clearing the content of cells takes their links",
    holds: ({ status, traits }) => status === "changed" && traits.includes("clears links"),
  },
  {
    why: "recorded in Excel: clearing the format of cells takes their conditional formats",
    holds: ({ status, traits }) =>
      status === "changed" && traits.includes("clears conditional formats"),
  },
  {
    why: "recorded in Excel: a sort leaves hidden rows and those of a group where they are",
    holds: ({ status, traits }) =>
      status === "changed" && traits.includes("sorts beside hidden or grouped rows"),
  },
  {
    why: "decided: rules go with their cells, also in parts, and today a rule has one area",
    holds: ({ status, traits }) => status === "changed" && traits.includes("moves rules"),
  },
  {
    why: "decided: a conditional format changes how its cells look, so it asks their locks",
    holds: ({ kind, was_applied, codes }) =>
      kind === "setFormats" && was_applied && codes.includes("protected"),
  },
  {
    why: "recorded in Excel: a lock never decides about notes",
    holds: ({ kind, was_applied, status }) =>
      /^(set|remove)Note$/.test(kind) && !was_applied && status === "changed",
  },
  {
    why: "decided: a link doesn't leave closed cells, and today only its new cells are asked",
    holds: ({ kind, was_applied, codes }) =>
      kind === "setHyperlink" && was_applied && codes.includes("protected"),
  },
  {
    why: "decided: changing or removing a protected range needs its permission",
    holds: ({ kind, was_applied, codes }) =>
      /^(set|remove)ProtectedRange$/.test(kind) && was_applied && codes.includes("protected"),
  },
  {
    why: "asked on Dec 26, 2026: a person can't undo a lock of their own that has no permission",
    holds: ({ kind, was_applied, codes }) =>
      kind === "undo" && was_applied && codes.includes("protected"),
  },
  {
    why: "recorded in Excel: closed cells don't keep their sheet's tab from changing",
    holds: ({ kind, was_applied, status }) =>
      /^(renameSheet|moveSheet|setSheetVisibility)$/.test(kind) &&
      !was_applied &&
      status === "changed",
  },
  {
    why: "decided on Dec 25, 2026: a protected range doesn't stop heights, hiding or groups",
    holds: ({ kind, was_applied, status }) =>
      kind === "setRowMeta" && !was_applied && status === "changed",
  },
  {
    why: "decided: a rule doesn't leave closed cells, and today only its undo is refused",
    holds: ({ kind, was_applied, codes }) =>
      /^(set|remove)ValidationRule$/.test(kind) && was_applied && codes.includes("protected"),
  },
  {
    why: "being recorded in Excel: a sort over a spill that fills cells of one row",
    holds: ({ kind, was_applied, codes }) =>
      kind === "sort" && was_applied && codes.includes("splits-spill"),
  },
];

type Below = (limit: number) => number;

function random_from(seed: number): Below {
  let state = seed >>> 0;

  return (limit) => {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) % limit;
  };
}

function one_of<Entry>(below: Below, entries: readonly Entry[]): Entry {
  const entry = entries[below(entries.length)];
  if (entry === undefined) throw new Error("There is nothing to choose from");
  return entry;
}

function engine_of(store: SheetwriteStore) {
  const engine = storeEngine(store);
  if (engine === null) throw new Error("The store has no engine");

  // The engine's own handle is private, and only this comparison needs both ways at once.
  const wasm = Reflect.get(engine, "wasm") as CellStore;
  return { engine, wasm };
}

function area(below: Below, { id: sheet, rowCount, columns }: Sheet): Range {
  const start = { row: below(rowCount - 2), col: below(columns.length - 2) };
  return { sheet, start, end: { row: start.row + below(3), col: start.col + below(3) } };
}

/** Each cell has a value and a color of its own, so that a moved one is told apart. */
function first_cells(below: Below): DocumentOp[] {
  const [rows, columns] = [ROWS - 3, COLUMNS - 2];

  return ["a", "b"].flatMap((sheet, at) =>
    Array.from({ length: rows * columns }, (_, place): DocumentOp => {
      const number = at * 1_000 + place + 1;
      const from = one_of(below, ["", "", "Data!", "'It''s 2'!"]);
      const src = `=SUM(${from}A${1 + below(4)}:C${5 + below(6)})+${number}`;
      const value = one_of(below, [number, number, number, `t${number}`, null]);
      return {
        op: "set",
        addr: { sheet, row: Math.floor(place / columns), col: place % columns },
        value: below(6) === 0 ? { kind: "formula", src } : { kind: "literal", value },
        style: { font: { color: `#${number.toString(16).padStart(6, "0")}` } },
      };
    }),
  );
}

/** Objects that no step names, and that follow the cells. */
function first_objects(below: Below, has_locks: boolean): DocumentOp[] {
  return ["a", "b"].flatMap((sheet) => {
    const square = (): Range => {
      const start = { row: below(ROWS - 2), col: below(COLUMNS - 2) };
      return { sheet, start, end: { row: start.row + 1, col: start.col + 1 } };
    };
    const merged = square();
    const merge = {
      r0: merged.start.row,
      c0: merged.start.col,
      r1: merged.end.row,
      c1: merged.end.col,
    };
    const url = "https://example.com/";
    const beside: DocumentOp[] = [
      { op: "setNote", addr: { sheet, ...square().start }, text: "a note" },
      {
        op: "setHyperlink",
        sheet,
        hyperlink: { id: `l${sheet}`, ranges: [square()], target: { kind: "external", url } },
      },
      { op: "addMerge", sheet, merge },
    ];
    const protectedRange = { id: `p${sheet}`, ranges: [square()] };

    return [
      ...beside.filter(() => below(2) === 0),
      ...(has_locks ? [{ op: "setProtectedRange", sheet, protectedRange } as const] : []),
    ];
  });
}

type Make = (below: Below, sheet: Sheet, store: SheetwriteStore) => DocumentOp[];

const set: Make = (below, { id: sheet, rowCount, columns }) => {
  const src = `=A${1 + below(ROWS)}*2`;
  const style = one_of(below, [{}, { style: null }, { style: { font: { bold: true } } }]);
  const value = one_of(below, [below(9), "text", null, true]);

  return [
    {
      op: "set",
      addr: { sheet, row: below(rowCount), col: below(columns.length) },
      value: below(3) === 0 ? { kind: "formula", src } : { kind: "literal", value },
      ...style,
    },
  ];
};

const setRangeStyle: Make = (below, sheet) => {
  const style = one_of(below, [null, { font: { bold: true } }, { numberFormat: { code: "0.00" } }]);
  return [{ op: "setRangeStyle", range: area(below, sheet), style }];
};

const clearRange: Make = (below, sheet) => {
  const parts = one_of(below, [{}, { style: false }, { contents: false }]);
  return [{ op: "clearRange", range: area(below, sheet), ...parts }];
};

/** The ids that patches gave, not those that the workbook gave to the same objects. */
function given_id(below: Below, ids: readonly (string | undefined)[], fresh: string): string {
  return one_of(below, [...ids, fresh]) ?? fresh;
}

/** Makes one step of each kind. The ones that aren't here wait for their edit. */
const KINDS: Record<string, Make> = {
  set,
  setRangeStyle,
  clearRange,
  spill: (below, { id: sheet, rowCount, columns }) => {
    const src = `=SEQUENCE(${1 + below(3)},${1 + below(3)})`;
    const addr = { sheet, row: below(rowCount), col: below(columns.length) };
    return [{ op: "set", addr, value: { kind: "formula", src } }];
  },
  setRange: (below, sheet) => {
    const range = area(below, sheet);
    const width = range.end.col - range.start.col + 1;
    const count = width * (range.end.row - range.start.row + 1);
    const has_gaps = below(2) === 0;
    const cells = Array.from({ length: count }, (_, offset) => ({
      rowOffset: Math.floor(offset / width),
      colOffset: offset % width,
      value: { kind: "literal", value: below(100) } as const,
      ...one_of(below, [{}, { style: null }, { style: { font: { italic: true } } }]),
    }));
    return [{ op: "setRange", range, cells: cells.filter(() => !has_gaps || below(3) > 0) }];
  },
  setBlock: (below, sheet) => {
    const range = area(below, sheet);
    const rowCount = range.end.row - range.start.row + 1;
    const colCount = range.end.col - range.start.col + 1;
    const values = Array.from({ length: rowCount * colCount }, () => below(100));
    const styleTable = [null, { font: { bold: true } }, { numberFormat: { code: "0%" } }];
    const styles = { styleTable, styleIds: values.map(() => below(styleTable.length)) };
    const block = { rowCount, colCount, values, ...(below(2) === 0 ? styles : {}) };
    return [{ op: "setBlock", range, block }];
  },
  sort: (below, { id: sheet, rowCount, columns }, store) => {
    const range = {
      sheet,
      start: { row: below(3), col: 0 },
      end: { row: rowCount - 1 - below(3), col: columns.length - 1 },
    };
    const keys = [{ col: below(3), ascending: below(2) === 0 }];
    const plan = engine_of(store).engine.sortRangePlan(range, keys, below(2) === 0);
    return plan.kind === "move" ? [...plan.operations] : [];
  },
  pushCells: (below, sheet) => {
    const { start, end } = area(below, sheet);
    const by = 1 + below(2);
    const is_down = below(2) === 0;
    const last = is_down
      ? { row: sheet.rowCount - 1 - by, col: end.col }
      : { row: end.row, col: sheet.columns.length - 1 - by };
    if (last.row < start.row || last.col < start.col) return [];

    const range = { sheet: sheet.id, start, end: last };
    const row = start.row + (is_down ? by : 0);
    const col = start.col + (is_down ? 0 : by);
    return [{ op: "moveCells", range, to: { sheet: sheet.id, row, col }, shift: true }];
  },
  pullCells: (below, sheet) => {
    const { start, end } = area(below, sheet);
    const by = 1 + below(2);
    const is_up = below(2) === 0;
    const from = { row: start.row + (is_up ? by : 0), col: start.col + (is_up ? 0 : by) };
    const last = is_up
      ? { row: sheet.rowCount - 1, col: end.col }
      : { row: end.row, col: sheet.columns.length - 1 };
    if (from.row > last.row || from.col > last.col) return [];

    const range = { sheet: sheet.id, start: from, end: last };
    return [{ op: "moveCells", range, to: { sheet: sheet.id, ...start }, shift: true }];
  },
  moveCells: (below, sheet) => {
    const range = area(below, sheet);
    const other = sheet.id === "a" ? "b" : "a";
    const to = { sheet: below(3) === 0 ? other : sheet.id, row: below(LINES_MIN), col: below(2) };
    const { row, col } = range.start;
    // The grid doesn't cut cells to where they are.
    const stays = to.sheet === sheet.id && to.row === row && to.col === col;
    return stays ? [] : [{ op: "moveCells", range, to }];
  },
  addRows: (below, { id: sheet, rowCount }) => [
    { op: "addRows", sheet, at: below(rowCount), count: 1 + below(2) },
  ],
  removeRows: (below, { id: sheet, rowCount }) => [
    { op: "removeRows", sheet, at: below(rowCount - 2), count: 1 + below(2) },
  ],
  removeColumns: (below, { id: sheet, columns }) => [
    { op: "removeColumns", sheet, at: below(columns.length - 1), count: 1 },
  ],
  moveRows: (below, { id: sheet, rowCount }) => [
    { op: "moveRows", sheet, from: below(rowCount - 2), count: 2, to: below(rowCount - 2) },
  ],
  moveColumns: (below, { id: sheet, columns }) => [
    { op: "moveColumns", sheet, from: below(columns.length), count: 1, to: below(columns.length) },
  ],
  setNote: (below, sheet) => {
    const addr = { sheet: sheet.id, ...area(below, sheet).start };
    const shown = one_of(below, [{}, { visible: true }, { visible: false }]);
    return [{ op: "setNote", addr, text: `note ${below(1_000)}`, ...shown }];
  },
  removeNote: (below, { id: sheet, notes = [] }) =>
    notes.length === 0
      ? []
      : [{ op: "setNote", addr: { ...one_of(below, notes).addr, sheet }, text: null }],
  setHyperlink: (below, sheet) => {
    const ids = (sheet.hyperlinks ?? []).map(({ id }) => id);
    const target = one_of(below, [
      { kind: "external", url: `https://example.com/${below(1_000)}` } as const,
      { kind: "internal", range: area(below, sheet) } as const,
    ]);
    const label = one_of(below, [{}, { display: `label ${below(1_000)}` }]);
    const id = given_id(below, ids, `link ${below(1_000_000)}`);
    const hyperlink = { id, ranges: [area(below, sheet)], target, ...label };
    return [{ op: "setHyperlink", sheet: sheet.id, hyperlink }];
  },
  removeHyperlink: (below, { id: sheet, hyperlinks = [] }) =>
    hyperlinks.length === 0
      ? []
      : [{ op: "removeHyperlink", sheet, id: one_of(below, hyperlinks).id }],
  // As the grid merges: the first content stays, in the first cell.
  addMerge: (below, sheet) => {
    const { start } = area(below, sheet);
    const end = { row: start.row + 1, col: start.col + 1 };
    const range = { sheet: sheet.id, start, end };
    const cells = [below(100), null, null, null].map((value, offset) => ({
      rowOffset: offset >> 1,
      colOffset: offset & 1,
      value: { kind: "literal", value } as const,
    }));
    const merge = { r0: start.row, c0: start.col, r1: end.row, c1: end.col };
    return [
      { op: "addMerge", sheet: sheet.id, merge },
      { op: "setRange", range, cells },
    ];
  },
  removeMerge: (below, { id: sheet, merges = [] }) =>
    merges.length === 0 ? [] : [{ op: "removeMerge", sheet, merge: one_of(below, merges) }],
  setProtectedRange: (below, sheet) => {
    const ids = (sheet.protectedRanges ?? []).map(({ id }) => id);
    const id = given_id(below, ids, `closed ${below(1_000_000)}`);
    const label = one_of(below, [{}, { label: "closed" }]);
    const protectedRange = { id, ranges: [area(below, sheet)], ...label };
    return [{ op: "setProtectedRange", sheet: sheet.id, protectedRange }];
  },
  removeProtectedRange: (below, { id: sheet, protectedRanges = [] }) =>
    protectedRanges.length === 0
      ? []
      : [{ op: "removeProtectedRange", sheet, id: one_of(below, protectedRanges).id }],
  setValidationRule: (below, sheet) => {
    const ids = (sheet.validationRules ?? []).map(({ id }) => id);
    const conditions: DataValidationCondition[] = [
      { kind: "any" },
      { kind: "list", values: ["a", 1, true], allowCustom: true },
      { kind: "list", source: "=$A$1:$A$3" },
      { kind: "number", integer: true, comparison: { operator: "between", min: 1, max: "=B2" } },
      { kind: "number" },
      { kind: "date", comparison: { operator: "greaterThan", value: 40_000 } },
      { kind: "time", comparison: { operator: "lessThanOrEqual", value: 0.5 } },
      { kind: "textLength", comparison: { operator: "notEqual", value: 3 } },
      { kind: "custom", formula: "=A1>0" },
      { kind: "checkbox", checkedValue: "yes", uncheckedValue: "no" },
    ];
    const rule = {
      id: given_id(below, ids, `rule ${below(1_000_000)}`),
      range: area(below, sheet),
      condition: one_of(below, conditions),
      policy: one_of(below, ["reject", "warn", "allow"] as const),
      ...one_of(below, [{}, { allowBlank: false }, { inCellDropdown: false }]),
      ...one_of(below, [{}, { helpText: "no", errorTitle: "Stop" }]),
      ...one_of(below, [{}, { inputTitle: "Here", inputMessage: "type", showInputMessage: false }]),
    };
    return [{ op: "setValidationRule", sheet: sheet.id, rule }];
  },
  setFormats: (below, sheet) => {
    const thresholds = [{ type: "min" } as const, { type: "percent", value: 50 } as const];
    const conditions: ConditionalFormatPredicate[] = [
      { kind: "greaterThan", value: below(50) },
      { kind: "equal", value: "text" },
      { kind: "formula", source: "=A1>2" },
      { kind: "top", rank: 3, percent: true },
      { kind: "duplicates" },
      { kind: "colorScale", points: thresholds.map((at) => ({ ...at, color: "#ff0000" })) },
      { kind: "dataBar", min: { type: "autoMin" }, max: { type: "autoMax" }, color: "#00ff00" },
      {
        kind: "iconSet",
        icons: "3Arrows",
        thresholds: [...thresholds, { type: "percent", value: 70, operator: ">" }],
        reverse: true,
      },
    ];
    const added: ConditionalFormatRule = {
      range: area(below, sheet),
      when: one_of(below, conditions),
      style: one_of(below, [{ font: { bold: true } }, { fill: { solid: "#00ffff" } }]),
      ...one_of(below, [{}, { stopIfTrue: true }]),
    };
    const rules = [...(sheet.conditionalFormats ?? [])];
    const at = below(rules.length + 1);
    // One more, one instead of another, one less, or the same ones in another order.
    const conditionalFormats = one_of(below, [
      rules.toSpliced(at, 0, added),
      rules.toSpliced(at, 0, added),
      rules.toSpliced(at, 1, added),
      rules.toSpliced(at, 1),
      rules.toReversed(),
    ]);
    return [{ op: "setSheetMeta", sheet: sheet.id, patch: { conditionalFormats } }];
  },
  setRowMeta: (below, { id: sheet, rowCount }) => {
    const row = below(rowCount - 2);
    const meta = one_of(below, [
      null,
      { height: 31 },
      { hidden: true },
      { height: 40, hidden: true },
    ]);
    const count = 1 + below(2);
    return Array.from({ length: count }, (_, at) => ({
      op: "setRowMeta" as const,
      sheet,
      row: row + at,
      meta,
    }));
  },
  setGroups: (below, { id: sheet }) => {
    const [start, gap] = [below(3), 2 + below(3)];
    const groups = [
      { start, end: start + below(2), collapsed: below(3) === 0 },
      { start: start + gap + 1, end: start + gap + 2, collapsed: below(3) === 0 },
    ];
    return [{ op: "setSheetMeta", sheet, patch: { rowGroups: groups.slice(below(3)) } }];
  },
  freeze: (below, { id: sheet }) => [
    { op: "setSheetMeta", sheet, patch: { frozenRows: below(4), frozenCols: below(3) } },
  ],
  setTabColor: (below, { id: sheet }) => {
    const tabColor = one_of(below, [null, "#112233", "#445566"]);
    return [{ op: "setSheetMeta", sheet, patch: { tabColor } }];
  },
  renameSheet: (below, { id: sheet }) => [
    { op: "renameSheet", sheet, name: `Sheet ${sheet} ${below(1_000)}` },
  ],
  moveSheet: (below, { id: sheet }) => [{ op: "moveSheet", sheet, to: below(2) }],
  addSheet: (below) => {
    const columns = Array.from({ length: COLUMNS }, (_, at) => ({
      key: `n${at}`,
      header: "h",
      width: 80,
    }));
    const settings = one_of(below, [{}, { tabColor: "#778899" }, { frozenRows: 1 }]);
    const sheet = { id: "c", name: "New", order: below(3), rowCount: ROWS, columns, cells: [] };
    return [{ op: "addSheet", sheet: { ...sheet, ...settings } }];
  },
  removeSheet: (_below, { id: sheet }) => [{ op: "removeSheet", sheet }],
  setSheetVisibility: (below, { id: sheet }) => [
    { op: "setSheetVisibility", sheet, visibility: one_of(below, ["visible", "hidden"] as const) },
  ],
  removeValidationRule: (below, { id: sheet, validationRules = [] }) =>
    validationRules.length === 0
      ? []
      : [{ op: "removeValidationRule", sheet, id: one_of(below, validationRules).id }],
};

const meet = (one: MergeRange, other: MergeRange) =>
  one.r0 <= other.r1 && one.r1 >= other.r0 && one.c0 <= other.c1 && one.c1 >= other.c0;
const bounds = ({ start, end }: Pick<Range, "start" | "end">): MergeRange => ({
  r0: start.row,
  c0: start.col,
  r1: end.row,
  c1: end.col,
});

const crosses_frozen = ({ r0, c0, r1, c1 }: MergeRange, rows: number, columns: number) =>
  (r0 < rows && r1 >= rows) || (c0 < columns && c1 >= columns);

const lies_over_links = (area: MergeRange, { hyperlinks = [] }: Sheet) =>
  hyperlinks.some(({ ranges }) => ranges.some((range) => meet(area, bounds(range))));

const lies_over_objects = (area: MergeRange, sheet: Sheet) =>
  lies_over_links(area, sheet) ||
  (sheet.notes ?? []).some(({ addr }) => meet(area, bounds({ start: addr, end: addr }))) ||
  (sheet.merges ?? []).some((other) => meet(area, other));

const MOVING = /^(add|remove|move)(Rows|Columns)$|^moveCells$/;

/** What a step meets, where the two ways differ on purpose. */
function traits_of(
  patches: readonly DocumentOp[],
  sheet: Sheet,
  rows: readonly RowRun[],
  /** On any sheet: cells can move to another one, and formulas read them there. */
  has_rules: boolean,
): Trait[] {
  // A later patch of a step can meet what an earlier one has moved or set.
  const meets = (at: number, area: Range, objects: readonly { ranges: readonly Range[] }[]) =>
    at > 0
      ? objects.length > 0
      : objects.some(({ ranges }) => ranges.some((range) => meet(bounds(area), bounds(range))));
  const links = (sheet.hyperlinks ?? []).concat(
    patches.flatMap((patch) => (patch.op === "setHyperlink" ? [patch.hyperlink] : [])),
  );
  const formats = (sheet.conditionalFormats ?? []).concat(
    patches.flatMap((patch) =>
      patch.op === "setSheetMeta" ? (patch.patch.conditionalFormats ?? []) : [],
    ),
  );
  const drawn = formats.map(({ range, ranges = [] }) => ({ ranges: [range, ...ranges] }));
  const { frozenRows = 0, frozenCols = 0 } = sheet;

  return patches.flatMap((patch, at): Trait[] => {
    if (MOVING.test(patch.op)) return has_rules ? ["moves rules"] : [];

    switch (patch.op) {
      case "addMerge": {
        const crosses = crosses_frozen(patch.merge, frozenRows, frozenCols);
        return [
          ...(lies_over_objects(patch.merge, sheet) ? (["merges objects"] as const) : []),
          ...(crosses ? (["merges across frozen lines"] as const) : []),
        ];
      }
      case "clearRange":
        return [
          ...(patch.contents !== false && meets(at, patch.range, links)
            ? (["clears links"] as const)
            : []),
          ...(patch.style !== false && meets(at, patch.range, drawn)
            ? (["clears conditional formats"] as const)
            : []),
        ];
      case "setRangeStyle":
        return patch.style === null && meets(at, patch.range, drawn)
          ? ["clears conditional formats"]
          : [];
      case "permuteRows":
        return rows.some(({ depth, hidden }) => depth > 0 || hidden)
          ? ["sorts beside hidden or grouped rows"]
          : [];
      default:
        return [];
    }
  });
}

interface HeldRule {
  readonly areas: readonly string[];
  readonly id?: string;
  readonly priority?: number;
}

interface Rules {
  readonly validation: readonly HeldRule[];
  readonly formats: readonly HeldRule[];
}

function without_defaults(_key: string, value: unknown): unknown {
  if (value === null || value === false) return undefined;
  if (typeof value !== "object" || Array.isArray(value)) return value;

  return Object.fromEntries(Object.entries(value).sort(([one], [other]) => (one < other ? -1 : 1)));
}

/** The cells and objects of the engine, by place. Objects are compared without their ids. */
function held(
  store: SheetwriteStore,
  sheets: readonly Sheet[],
  rules_of: (sheet: Sheet) => Rules,
): Map<string, string> {
  const { engine, wasm } = engine_of(store);
  const seen = new Map<string, string>();
  const plain_order = (_key: string, value: unknown): unknown =>
    value === null || typeof value !== "object" || Array.isArray(value)
      ? value
      : Object.fromEntries(Object.entries(value).sort(([one], [other]) => (one < other ? -1 : 1)));

  for (const shown of sheets) {
    const { id, rowCount, columns } = shown;
    const { validation, formats } = rules_of(shown);
    // Only their order counts.
    const ranked = formats
      .toSorted((one, other) => (one.priority ?? 0) - (other.priority ?? 0))
      .map((format, priority) => ({ ...format, priority }));
    seen.set(`${id} rules`, ruled_cells(validation));
    seen.set(`${id} formats`, ruled_cells(ranked));
    const sheet = engine.sheets.handleOf(id);
    for (let row = 0; row < rowCount; row++) {
      for (let col = 0; col < columns.length; col++) {
        const { kind, num, string } = wasm.getCell(sheet, row, col);
        const number = wasm.cellStyleId(sheet, row, col);
        const style: unknown = JSON.parse(wasm.stylesAsJson(Uint32Array.of(number)));
        const content = [kind, num, string, wasm.formulaSource(sheet, row, col)];
        seen.set(`${id} ${row},${col}`, `${content} ${JSON.stringify(style, plain_order)}`);
      }
    }
    seen.set(`${id} rows`, wasm.rowSettings(sheet, 0, rowCount - 1));
    seen.set(`${id} frozen`, wasm.frozenPanes(sheet));
    for (const type of OBJECT_TYPES) {
      const objects: object[] = JSON.parse(wasm.sheetObjects(sheet, type) ?? "[]");
      const texts = objects.map((object) => JSON.stringify({ ...object, id: "" }, plain_order));
      seen.set(`${id} ${type}`, texts.sort().join());
    }
  }
  return seen;
}

/** Today's grid holds the rules itself, so both are compared as cells with their rule. */
function ruled_cells(rules: readonly HeldRule[]): string {
  const cells = rules.flatMap(({ areas, id: _own, ...rule }) => {
    const written_for = areas[0]?.split(":")[0];
    const text = JSON.stringify(rule, without_defaults);
    return areas.flatMap((written) => {
      const { start, end } = rangeOf("", written);
      const width = end.col - start.col + 1;
      return Array.from({ length: width * (end.row - start.row + 1) }, (_cell, offset) => {
        const row = start.row + Math.floor(offset / width);
        return `${row},${start.col + (offset % width)} for ${written_for}: ${text}`;
      });
    });
  });
  return cells.sort().join("; ");
}

function open_store(): SheetwriteStore {
  const columns = Array.from({ length: COLUMNS }, (_, at) => ({
    key: `k${at}`,
    header: "h",
    width: 80,
  }));

  return new SheetwriteStore({
    activeSheet: "a",
    sheets: [
      { id: "a", name: "Data", rowCount: ROWS, columns: structuredClone(columns) },
      { id: "b", name: "It's 2", rowCount: ROWS, columns: structuredClone(columns) },
    ],
  });
}

interface Tab {
  readonly name: string;
  readonly visibility?: string | undefined;
  readonly color?: string | undefined;
}

const shown_tabs = (tabs: readonly Tab[]) =>
  tabs
    .map(({ name, visibility = "visible", color = "no color" }) => `${name} ${visibility} ${color}`)
    .join(", ");

/** What the glue asks a workbook that is changed by edits. */
function held_by(store: SheetwriteStore, sheets: () => readonly Sheet[]): SlopHeld {
  const { engine, wasm } = engine_of(store);

  return new SlopHeld({
    objects: (sheet, type) =>
      JSON.parse(wasm.sheetObjects(engine.sheets.handleOf(sheet), type) ?? "[]"),
    rowRuns: (sheet) => readRowRuns(wasm, engine.sheets.handleOf(sheet), 0, ROWS * 2),
    conditionalFormats: (sheet) =>
      sheets().find(({ id }) => id === sheet)?.conditionalFormats ?? [],
  });
}

/** Tells what differs first, or `undefined`. Counts each step by its kind. */
function run_story(seed: number, tally: Map<string, number>): string | undefined {
  const below = random_from(seed);
  const patched = open_store();
  const edited = open_store();
  const { engine, wasm } = engine_of(edited);
  // Both ways hold the same, or the story has ended.
  const objects = held_by(edited, () => patched.getWorkbook().sheets);
  let history_count = 0;
  const refusals: string[] = [];
  const controller = new DocumentController({
    store: patched,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => refusals.push(...issues.map(({ message }) => message)),
    onHistoryApplied: () => {
      history_count++;
    },
  });

  const start = [first_cells(below), ...first_objects(below, seed % 2 === 0).map((one) => [one])];
  for (const store of [patched, edited]) {
    for (const patches of start) store.applyTransaction({ patches });
  }

  let had_frozen_merge = false;
  const steps: string[] = [];
  const count = (what: string) => tally.set(what, (tally.get(what) ?? 0) + 1);
  const make_step = (): Step | undefined => {
    const { sheets } = patched.getWorkbook();
    const way = below(10);
    if (way >= 6 && steps.length > 0) {
      const kind = way < 9 ? "undo" : "redo";
      const count_before = history_count;
      controller[kind]();
      steps.push(kind);
      const was_applied = history_count > count_before;
      return { kind, was_applied, traits: [], ...read(wasm[kind](UNDO_OPTIONS)) };
    }

    const sheet = one_of(below, sheets);
    if (sheet.rowCount < LINES_MIN || sheet.columns.length < LINES_MIN) return undefined;
    let kind = "";
    let patches: DocumentOp[] = [];
    // Few sheets have an object to remove, so those that do are asked for it more often.
    const removes = below(4) === 0;
    const kinds = Object.entries(KINDS).filter(([name]) => !removes || name.startsWith("remove"));
    for (let attempt = 0; attempt < 8 && patches.length === 0; attempt++) {
      const [chosen, make] = one_of(below, kinds);
      kind = chosen;
      patches = make(below, sheet, patched);
    }
    // Another patch in the same step, on cells that every sheet has.
    const corner = { ...sheet, rowCount: LINES_MIN - 1, columns: sheet.columns.slice(0, 4) };
    if (patches.length > 0 && below(3) === 0) {
      patches.push(...one_of(below, [set, setRangeStyle, clearRange])(below, corner, patched));
    }

    const { edits, blocks, waitsFor, refused } = slopEditsOf(patches, sheets, objects);
    expect([...waitsFor, ...refused]).toEqual([]);
    const list = JSON.stringify(edits);
    // Today an edit that changes nothing is a step to undo. In Excel and in the workbook it isn't.
    if (read(wasm.check(list, EDIT_OPTIONS, blocks)).status === "unchanged") return undefined;

    steps.push(JSON.stringify(patches));
    const has_rules = sheets.some(
      (one) => one.validationRules?.length || one.conditionalFormats?.length,
    );
    const traits = traits_of(
      patches,
      sheet,
      readRowRuns(wasm, engine.sheets.handleOf(sheet.id), 0, ROWS * 2),
      has_rules,
    );
    const { status } = controller.commit(patches, "api");
    const { changed, ...answer } = read(wasm.edit(list, EDIT_OPTIONS, blocks));
    objects.readAnswer(changed);
    return { kind, was_applied: status === "applied", traits, ...answer };
  };

  const tell = (what: string) =>
    [`story ${seed}: ${steps.join(" > ")}`, what, ...refusals.slice(-1)].join("\n  ");
  try {
    for (let at = 0; at < STEPS; at++) {
      const step = make_step();
      if (step === undefined) continue;

      count(step.kind);
      const known = KNOWN_DIFFERENCES.find(({ holds }) => holds(step));
      if (known !== undefined) {
        count(known.why);
        return undefined;
      }
      if (step.was_applied !== (step.status === "changed")) return tell(JSON.stringify(step));

      const { sheets } = patched.getWorkbook();
      had_frozen_merge ||= sheets.some(({ merges = [], frozenRows = 0, frozenCols = 0 }) =>
        merges.some((merge) => crosses_frozen(merge, frozenRows, frozenCols)),
      );
      const read_rules = (id: string, type: string) =>
        JSON.parse(wasm.sheetObjects(engine.sheets.handleOf(id), type) ?? "[]");
      const tabs = shown_tabs(sheets.map(({ tabColor: color, ...tab }) => ({ ...tab, color })));
      const tabs_now = shown_tabs(JSON.parse(wasm.tabs()));
      if (tabs !== tabs_now) return tell(`tabs: ${tabs} | ${tabs_now}`);
      // The grid gives a new sheet its number, and the workbook doesn't tell its own yet.
      if (/^(add|remove)Sheet$/.test(step.kind)) return undefined;

      const now = held(edited, sheets, ({ id }) => ({
        validation: read_rules(id, "validationRule"),
        formats: read_rules(id, "conditionalFormat"),
      }));
      const before = held(patched, sheets, ({ validationRules = [], conditionalFormats = [] }) => ({
        validation: validationRules.map(slopValidationRule),
        formats: conditionalFormats.map(slopConditionalFormat),
      }));
      for (const [place, was] of before) {
        if (now.get(place) !== was) return tell(`${place}: ${was} | ${now.get(place)}`);
      }
      count("states");
      for (const kind of ["rules", "formats"]) {
        if (sheets.some(({ id }) => before.get(`${id} ${kind}`))) count(`states with ${kind}`);
      }
    }
    return undefined;
  } catch (error) {
    // Today's undo can't put back a merge that lies across frozen lines.
    if (had_frozen_merge && String(error).includes("this workbook stopped")) {
      count("a bug of today's grid: undo beside a merge across frozen lines stops it");
      return undefined;
    }
    return tell(String(error));
  } finally {
    controller.destroy();
    patched.dispose();
    edited.dispose();
  }
}

interface Answer {
  readonly status: string;
  readonly problems: readonly { readonly code: string }[];
  readonly changedObjects: readonly SlopChangedObject[];
}

function read(answer: string) {
  const { status, problems, changedObjects }: Answer = JSON.parse(answer);
  return { status, codes: problems.map(({ code }) => code), changed: changedObjects };
}

beforeAll(async () => {
  await initSheetwrite();
});

const merge = { r0: 1, c0: 4, r1: 2, c1: 5 };
const cells = (r0: number, c0: number, r1: number, c1: number): Range => ({
  sheet: "a",
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});
const FROZEN_MERGE: DocumentOp[] = [
  { op: "addMerge", sheet: "a", merge },
  { op: "setSheetMeta", sheet: "a", patch: { frozenRows: 2, frozenCols: 5 } },
];
const RULE: DocumentOp = {
  op: "setValidationRule",
  sheet: "a",
  rule: { id: "rule", range: cells(1, 4, 3, 5), condition: { kind: "number" }, policy: "reject" },
};

/** Today, the first two stop the whole grid, and the others can't be undone. */
const UNDONE: readonly [what: string, before: DocumentOp[], step: DocumentOp][] = [
  ["a deleted column", FROZEN_MERGE, { op: "removeColumns", sheet: "a", at: 4, count: 1 }],
  ["a deleted row", FROZEN_MERGE, { op: "removeRows", sheet: "a", at: 2, count: 1 }],
  ["both columns", FROZEN_MERGE, { op: "removeColumns", sheet: "a", at: 4, count: 2 }],
  ["all its rows", FROZEN_MERGE, { op: "removeRows", sheet: "a", at: 1, count: 4 }],
  [
    "a cut merge",
    FROZEN_MERGE,
    { op: "moveCells", range: cells(1, 4, 4, 5), to: { sheet: "a", row: 5, col: 0 } },
  ],
  [
    "cells cut over it",
    FROZEN_MERGE,
    { op: "moveCells", range: cells(5, 0, 8, 1), to: { sheet: "a", row: 1, col: 4 } },
  ],
  [
    "a merge cut to another sheet",
    FROZEN_MERGE,
    { op: "moveCells", range: cells(1, 4, 4, 5), to: { sheet: "b", row: 0, col: 0 } },
  ],
  ["cells taken apart", FROZEN_MERGE, { op: "removeMerge", sheet: "a", merge }],
];

/** A workbook that is changed by edits alone, with a value in most cells. */
function open_edited() {
  const store = open_store();
  const { engine, wasm } = engine_of(store);
  const { sheets } = store.getWorkbook();
  const objects = held_by(store, () => []);
  const rules_of = ({ id }: Sheet): Rules => ({
    validation: JSON.parse(wasm.sheetObjects(engine.sheets.handleOf(id), "validationRule") ?? "[]"),
    formats: [],
  });
  const make = (patches: DocumentOp[]) => {
    const { edits, blocks } = slopEditsOf(patches, sheets, objects);
    const answer = read(wasm.edit(JSON.stringify(edits), EDIT_OPTIONS, blocks));
    objects.readAnswer(answer.changed);
    return answer;
  };

  const filled = first_cells(random_from(1)).filter(
    (patch) => patch.op !== "set" || patch.value.kind === "literal",
  );
  expect(make(filled).status).toBe("changed");

  return {
    make,
    undo: () => read(wasm.undo(UNDO_OPTIONS)),
    now: () => held(store, sheets, rules_of),
    dispose: () => store.dispose(),
  };
}

const DONE = { status: "changed", codes: [] };

test.each(UNDONE)("undo brings back %s", (_what, before, step) => {
  const { make, undo, now, dispose } = open_edited();
  expect(make(before)).toMatchObject(DONE);
  const was = now();

  expect(make([step])).toMatchObject(DONE);
  expect(now()).not.toEqual(was);
  expect(undo()).toMatchObject(DONE);
  expect(now()).toEqual(was);
  dispose();
});

/** Today the rule goes, and its undo is refused, so nothing brings it back. */
test.each([
  ["all its cells", cells(0, 0, 11, 7)],
  ["one of its cells", cells(2, 5, 2, 5)],
])("a rule stays while a lock closes %s", (_what, locked) => {
  const { make, now, dispose } = open_edited();
  expect(make([RULE])).toMatchObject(DONE);
  const protectedRange = { id: "lock", ranges: [locked] };
  expect(make([{ op: "setProtectedRange", sheet: "a", protectedRange }])).toMatchObject(DONE);
  const was = now();

  const answer = make([{ op: "removeValidationRule", sheet: "a", id: "rule" }]);
  expect(answer).toMatchObject({ status: "refused", codes: ["protected"] });
  expect(now()).toEqual(was);
  dispose();
});

test("edits end as today's patches do", () => {
  const tally = new Map<string, number>();
  const seeds = Array.from({ length: STORIES }, (_, at) => FIRST_SEED + at);
  const different = seeds.flatMap((seed) => run_story(seed, tally) ?? []);

  if (process.env.TELL === "1") {
    process.stdout.write(`${[...different, JSON.stringify([...tally])].join("\n")}\n`);
  }
  expect(different).toEqual([]);
  // A single story, run again for a failure, doesn't reach every kind.
  if (STORIES < 600) return;
  const others = ["undo", "redo", "states with rules", "states with formats"];
  for (const kind of [...Object.keys(KINDS), ...others]) {
    expect(tally.get(kind) ?? 0, kind).toBeGreaterThan(0);
  }
}, 600_000);
