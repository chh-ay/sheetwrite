// The same random steps as today's patches and as edits of the workbook, with undo and redo. Both
// must end the same, except for KNOWN_DIFFERENCES. A failing story names its number: SEED=17
// STORIES=1 bun test patches-to-edits. It goes when the grid makes only edits.

import { beforeAll, expect, test } from "bun:test";

import type { CellStore } from "@sheetwrite/wasm";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { storeEngine } from "../src/store/engine-registry.js";
import { slopEditsOf } from "../src/store/patches-to-edits.slop.js";
import type { Range } from "../src/types/coordinates.js";
import type { DocumentOp, Sheet } from "../src/types/document.js";

const FIRST_SEED = Number(process.env.SEED ?? 1);
const STORIES = Number(process.env.STORIES ?? 150);
const STEPS = 7;
const ROWS = 12;
const COLUMNS = 8;
/** Smaller sheets leave too little room for the areas below. */
const LINES_MIN = 5;
const OBJECT_TYPES = ["note", "link", "merge", "protectedRange", "spillHolder"];

const EDIT_OPTIONS = JSON.stringify({
  onRefusedCell: "rejectBatch",
  permissions: [],
  ignoreValidation: true,
});
const UNDO_OPTIONS = JSON.stringify({ onRefusedCell: "skip", permissions: [] });

interface Step {
  readonly kind: string;
  readonly was_applied: boolean;
  readonly status: string;
  readonly codes: readonly string[];
}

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
      const src = `=SUM(A${1 + below(4)}:C${5 + below(6)})+${number}`;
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
};

/** The cells and objects of the engine, by place. Objects are compared without their ids. */
function held(store: SheetwriteStore, sheets: readonly Sheet[]): Map<string, string> {
  const { engine, wasm } = engine_of(store);
  const seen = new Map<string, string>();
  const plain_order = (_key: string, value: unknown): unknown =>
    value === null || typeof value !== "object" || Array.isArray(value)
      ? value
      : Object.fromEntries(Object.entries(value).sort(([one], [other]) => (one < other ? -1 : 1)));

  for (const { id, rowCount, columns } of sheets) {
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
    for (const type of OBJECT_TYPES) {
      const objects: object[] = JSON.parse(wasm.sheetObjects(sheet, type) ?? "[]");
      const shown = objects.map((object) => JSON.stringify({ ...object, id: "" }, plain_order));
      seen.set(`${id} ${type}`, shown.sort().join());
    }
  }
  return seen;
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

/** Tells what differs first, or `undefined`. Counts each step by its kind. */
function run_story(seed: number, tally: Map<string, number>): string | undefined {
  const below = random_from(seed);
  const patched = open_store();
  const edited = open_store();
  const { wasm } = engine_of(edited);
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
      return { kind, was_applied: history_count > count_before, ...read(wasm[kind](UNDO_OPTIONS)) };
    }

    const sheet = one_of(below, sheets);
    if (sheet.rowCount < LINES_MIN || sheet.columns.length < LINES_MIN) return undefined;
    const [kind, make] = one_of(below, Object.entries(KINDS));
    const patches = make(below, sheet, patched);
    // Another patch in the same step, on cells that every sheet has.
    const corner = { ...sheet, rowCount: LINES_MIN - 1, columns: sheet.columns.slice(0, 4) };
    if (patches.length > 0 && below(3) === 0) {
      patches.push(...one_of(below, [set, setRangeStyle, clearRange])(below, corner, patched));
    }

    const { edits, blocks, waitsFor, refused } = slopEditsOf(patches, sheets);
    expect([...waitsFor, ...refused]).toEqual([]);
    const list = JSON.stringify(edits);
    // Today an edit that changes nothing is a step to undo. In Excel and in the workbook it isn't.
    if (read(wasm.check(list, EDIT_OPTIONS, blocks)).status === "unchanged") return undefined;

    steps.push(JSON.stringify(patches));
    const { status } = controller.commit(patches, "api");
    const answer = read(wasm.edit(list, EDIT_OPTIONS, blocks));
    return { kind, was_applied: status === "applied", ...answer };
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
      const now = held(edited, sheets);
      for (const [place, was] of held(patched, sheets)) {
        if (now.get(place) !== was) return tell(`${place}: ${was} | ${now.get(place)}`);
      }
      count("states");
    }
    return undefined;
  } finally {
    controller.destroy();
    patched.dispose();
    edited.dispose();
  }
}

function read(answer: string): { status: string; codes: string[] } {
  const { status, problems }: { status: string; problems: { code: string }[] } = JSON.parse(answer);
  return { status, codes: problems.map(({ code }) => code) };
}

beforeAll(async () => {
  await initSheetwrite();
});

test("edits end as today's patches do", () => {
  const tally = new Map<string, number>();
  const seeds = Array.from({ length: STORIES }, (_, at) => FIRST_SEED + at);
  const different = seeds.flatMap((seed) => run_story(seed, tally) ?? []);

  if (process.env.TELL === "1") process.stdout.write(`${JSON.stringify([...tally], null, 1)}\n`);
  expect(different).toEqual([]);
  // A single story, run again for a failure, doesn't reach every kind.
  if (STORIES < 100) return;
  for (const kind of [...Object.keys(KINDS), "undo", "redo"]) {
    expect(tally.get(kind) ?? 0, kind).toBeGreaterThan(0);
  }
}, 600_000);
