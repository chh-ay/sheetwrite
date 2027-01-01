import { installExternalLinks } from "../../packages/core/src/external-link.js";
import { encodePivotPayload, pivotRewrites, planPivotEdit } from "../../packages/core/src/pivot.js";
import { SlopDataModel } from "../../packages/core/src/store/data-model.slop.js";
import {
  CELL_STATE_UNLOADED,
  KIND_BOOL,
  KIND_EMPTY,
  KIND_ERROR,
  KIND_NUMBER,
  KIND_STRING,
} from "../../packages/core/src/store/wire-tags.js";
import type { DocumentOp, Sheet } from "../../packages/core/src/types/document.js";
import type * as Engine from "../../packages/wasm/loader.js";
import type {
  CellStore,
  EngineInstance,
  LostFormulas,
  MoveLosses,
} from "../../packages/wasm/loader.js";
import { Definitions, rangeOf, sheetId, sheetIndex } from "./definitions.js";
import { formulaTextFacts } from "./formula-text.js";
import {
  ChangeReport,
  cellName,
  columnName,
  inputFact,
  readRanges,
  readSaved,
  readValues,
  readWindow,
  textFact,
  type ReadableSheet,
  type SavedCell,
} from "./observe.js";
import { type MarkedCells, SpillMarks } from "./spill-marks.js";
import type {
  AreaReading,
  CellInput,
  ConditionalRule,
  Facts,
  Observation,
  Query,
  ReadArea,
  Rect,
  Step,
  StepOp,
  Storage,
} from "./types.js";

type WriteStep = Extract<Step, { op: "write" }>;

const WORKBOOK_SCOPE = -1;

/** The calls for names that `setNames` replaced after 0.8. */
interface OneNameStore {
  setNamedFormula(name: string, scope: number, formula: string): boolean;
  setNamedRange(
    name: string,
    scope: number,
    sheet: number,
    top: number,
    left: number,
    bottom: number,
    right: number,
  ): boolean;
}

/** The call for hidden rows that settings and `setFilteredRows` replaced after 0.8. */
interface RowVisibilityStore {
  setRowVisibility(sheet: number, manual: Uint32Array, kept: Uint32Array | null): boolean;
}

/** The call that the document's conditional formats replaced after 0.8. */
interface PackedRulesStore {
  setConditionalRules(
    sheet: number,
    kinds: Uint8Array,
    bounds: Uint32Array,
    numbers: Float64Array,
    texts: string[],
    flags: Uint8Array,
    thresholds: Float64Array,
    threshold_formulas: string[],
    areas: Uint32Array,
  ): void;
}
const REFUSED = "refused";
const PAGED_CHUNK_ROWS = 8;
const PREVIEW_FIELDS = 5;
const QUERY_LIMIT = 1_000;
const FILTER_CUSTOM = 5;
/** Past this many rows, an undo does not load a paged sheet's empty cells again. */
const LOADED_ROWS_LIMIT = 1_000;
/** A column as the pivot planner needs it, which only counts them. */
const BLANK_COLUMN = { key: "", header: "", width: 0 };
/** The handle of a sheet that a rebuilt workbook leaves out; the engine gives out none so high. */
const NO_HANDLE = 0xffff_ffff;

interface SheetState extends ReadableSheet {
  name: string;
  storage: Storage;
  live: boolean;
  /** The sheet as it was removed, for `restoreSheet`. */
  removed?: Image;
}

/** What a workbook holds that an edit can lose: the saved cells and definitions. */
interface Image {
  cells: Map<number, SavedCell[]>;
  sizes: Map<number, [rows: number, cols: number]>;
  /** The loaded row runs of each column of a paged sheet, as `loadedSpans` gives them. */
  loaded: Map<number, Uint32Array[]>;
  order: number[];
  names: string[];
  definitions: Definitions;
  marks: MarkedCells;
}

interface HistoryEntry {
  /** The spill marks before the edit and after it. */
  marks: { before: MarkedCells; after: MarkedCells };
  undo: () => void;
  /** Applies the edit again and gives its new undo. */
  redo: () => (() => void) | undefined;
}

/** A sheet's cells to write: null clears, and `style` 0 is the default style. */
interface PlacedCell {
  row: number;
  col: number;
  input: CellInput;
  style: number;
}

function same_input(left: SavedCell | undefined, right: SavedCell): boolean {
  return (
    left !== undefined &&
    left.style === right.style &&
    JSON.stringify(left.input) === JSON.stringify(right.input)
  );
}

function position(cell: { row: number; col: number }): string {
  return `${cell.row},${cell.col}`;
}

/** Edits that give no undo exactly when they were refused. */
const REFUSABLE: ReadonlySet<StepOp> = new Set([
  "insert",
  "delete",
  "moveAxis",
  "moveCells",
  "sort",
  "removeSheet",
  "renameSheet",
  "name",
  "removeName",
  "table",
  "removeTable",
  "pivots",
  "model",
]);

/**
 * Steps that are no edit of the workbook's user: spills then get their cells by
 * the marks alone, while in an edit the one that holds them keeps them.
 */
const NO_OWN_EDIT: ReadonlySet<StepOp> = new Set([
  "restoreSheet",
  "tick",
  "query",
  "preview",
  "text",
  "acknowledge",
  "undo",
  "redo",
]);

/**
 * Applies a case's steps to one store through the exported API, in the order
 * and with the batching a host uses: one mutation for each step, and undo by
 * the inverse edit plus the cells that the engine says it cannot restore.
 */
export class CaseDriver {
  readonly sheets: SheetState[] = [];
  store: CellStore;
  definitions = new Definitions();
  report: ChangeReport;
  /** Reads of a sheet too large to read whole. */
  partlyRead = 0;
  private order: number[] = [];
  private undo_stack: HistoryEntry[] = [];
  private redo_stack: HistoryEntry[] = [];
  private returns: string[] = [];
  /** Whether the saved cells and definitions say everything about the workbook. */
  rebuildable = true;
  /** The revision of the last edit, which `acknowledge` reports as stored. */
  private revision = 0n;
  /** The first edit that was refused; everything after it starts from another workbook. */
  private refused_edit: StepOp | undefined;
  /** Cells with a formula the engine refused or can't read, and the step that wrote it. */
  private readonly unread_cells = new Map<string, number>();
  private steps_applied = 0;
  private readonly marks = new SpillMarks(() => this.store);

  constructor(
    private readonly module: typeof Engine,
    readonly engine: EngineInstance,
    private readonly window: boolean,
  ) {
    this.store = new engine.CellStore();
    this.store.setRecalculationTracking(true);
    this.report = new ChangeReport(false, new Uint32Array(), this.index_of);
  }

  private index_of = (handle: number): number =>
    this.sheets.find((sheet) => sheet.handle === handle)?.index ?? -1;

  private sheet(index: number): SheetState {
    const sheet = this.sheets[index];
    if (!sheet) throw new Error(`the case has no sheet ${index}`);
    return sheet;
  }

  private note(value: unknown): void {
    this.returns.push(typeof value === "string" ? value : (JSON.stringify(value) ?? "undefined"));
  }

  get undoDepth(): number {
    return this.undo_stack.length;
  }

  liveSheets(): SheetState[] {
    return this.sheets.filter(({ live }) => live);
  }

  apply(step: Step): void {
    this.returns = [];
    this.steps_applied += 1;
    if (step.op === "transfer") {
      this.transfer();
      return;
    }

    const is_page = step.op === "write" && step.how === "page";
    const before = this.marks.read(this.live_handles());
    let entry: HistoryEntry | undefined;

    if (is_page) this.store.beginPageLoad();
    else if (step.op === "acknowledge") this.store.acknowledgeRevision(this.revision);
    else this.revision = this.store.beginMutation();
    if (step.op === "undo") this.undo();
    else if (step.op === "redo") this.redo();
    else {
      const undo = this.edit(step);
      if (undo) {
        entry = { undo, redo: this.redo_of(step), marks: { before, after: before } };
        this.undo_stack.push(entry);
        this.redo_stack = [];
      } else if (REFUSABLE.has(step.op)) this.refused_edit ??= step.op;
    }

    this.commit(!is_page && !NO_OWN_EDIT.has(step.op));
    if (entry) entry.marks.after = this.marks.read(this.live_handles());
  }

  private live_handles(): number[] {
    return this.liveSheets().map(({ handle }) => handle);
  }

  private commit(own_edit: boolean): void {
    // A build from before the marks takes no argument and leaves it out.
    const count = this.store.commitSources(own_edit);
    if (own_edit) this.marks.keepHolders();
    this.definitions.refreshFormulas(({ name, scope }) =>
      this.store.namedFormulaSource(name, this.scope(scope)),
    );

    const packed = count > 0 ? this.store.recalculatedRects() : new Uint32Array();
    this.report = new ChangeReport(count < 0, packed, this.index_of);
  }

  private undo(): void {
    const entry = this.undo_stack.pop();
    if (!entry) return;
    entry.undo();
    this.marks.restore(this.live_handles(), entry.marks.before);
    this.redo_stack.push(entry);
  }

  /** How `step` is applied again; a sheet it added comes back as the same sheet. */
  private redo_of(step: Step): HistoryEntry["redo"] {
    if (step.op !== "sheet") return () => this.edit(step);
    const index = this.sheets.length - 1;
    return () => this.restore_removed(index);
  }

  private redo(): void {
    const entry = this.redo_stack.pop();
    const undo = entry?.redo();
    if (!entry || !undo) return;
    this.marks.restore(this.live_handles(), entry.marks.after);
    this.undo_stack.push({ ...entry, undo });
  }

  /** Applies one edit and gives its undo, or nothing for a step that history does not hold. */
  private edit(step: Step): (() => void) | undefined {
    const { store } = this;
    switch (step.op) {
      case "sheet":
        return this.add_sheet(step);
      case "write":
        return this.write(step);
      case "fill":
        return this.fill(step);
      case "rules":
        this.set_rules(step);
        return undefined;
      case "clear":
        return this.clear(step);
      case "insert":
      case "delete":
        return this.resize(step);
      case "moveAxis":
        return this.move_axis(step);
      case "moveCells":
        return this.move_cells(step);
      case "sort":
        return this.sort(step);
      case "removeSheet":
        return this.remove_sheet(step.sheet);
      case "restoreSheet":
        return this.restore_removed(step.sheet);
      case "renameSheet":
        return this.rename_sheet(step);
      case "orderSheets":
        return this.order_sheets(step.order);
      case "name":
      case "removeName":
      case "table":
      case "removeTable":
      case "pivots":
      case "model":
        return this.define(step);
      case "links":
        this.rebuildable = false;
        this.note(installExternalLinks(store, step.links));
        return undefined;
      case "hide":
        this.rebuildable = false;
        this.note(this.hide(step));

        return undefined;
      case "iterate":
        this.rebuildable = false;
        this.note(store.setIterativeCalculation(step.enabled, step.iterations, step.change));
        return undefined;
      case "tick":
        this.note(store.recomputeVolatile(step.serial));
        return undefined;
      case "query":
        this.note(this.query(step.query));
        return undefined;
      case "preview":
        this.note(this.preview(step.sheet, step.row, step.col, step.formula));
        return undefined;
      case "text":
        for (const fact of formulaTextFacts(this.module, this.engine, step.formulas))
          this.note(fact);
        return undefined;
      case "acknowledge":
      case "undo":
      case "redo":
      case "transfer":
        return undefined;
    }
  }

  /** Hides exactly the rows that `step` names, and those that its filter does not keep. */
  private hide(step: Extract<Step, { op: "hide" }>): boolean {
    const { handle } = this.sheet(step.sheet);
    const kept = step.kept && Uint32Array.from(step.kept);
    if (!("setFilteredRows" in this.store)) {
      const older = this.store as RowVisibilityStore;
      return older.setRowVisibility(handle, Uint32Array.from(step.manual), kept);
    }

    const hidden = new Set(step.manual);
    const rows = Array.from({ length: this.store.rowCount(handle) }, (_, row) => ({
      firstIndex: row,
      lastIndex: row,
      settings: { isHidden: hidden.has(row) },
    }));
    const change = { type: "settings", sheetId: sheetId(step.sheet), put: { rows } };
    const answer: object = JSON.parse(this.store.changeObjects(JSON.stringify([change]), false));

    return !("refused" in answer) && this.store.setFilteredRows(handle, kept);
  }

  private allocate(name: string, rows: number, cols: number, storage: Storage): number {
    if (storage === "dense") return this.store.addSheet(cols, rows);
    const handle = this.store.addPagedSheet(cols, rows, PAGED_CHUNK_ROWS, 0, 0);
    this.note(`paged ${name}`);
    return handle;
  }

  private add_sheet(step: Extract<Step, { op: "sheet" }>): () => void {
    const index = this.sheets.length;
    const handle = this.allocate(step.name, step.rows, step.cols, step.storage);
    this.sheets.push({ index, handle, name: step.name, storage: step.storage, live: true });
    this.note(this.store.setSheetName(handle, sheetId(index), step.name));
    this.marks.track(sheetId(index), handle);
    this.order.push(index);
    this.note(this.store.setSheetOrder(this.handles(this.order)));

    return () => {
      this.remove_sheet(index);
    };
  }

  private handles(order: readonly number[]): Uint32Array {
    return Uint32Array.from(order, (index) => this.sheet(index).handle);
  }

  private write(step: WriteStep): (() => void) | undefined {
    const { handle } = this.sheet(step.sheet);
    if (step.legacy) return this.write({ ...step, legacy: false, cells: this.modern(step.cells) });
    const rows = step.cells.length;
    const cols = step.cells[0]?.length ?? 0;
    const before = this.store.captureRange(handle, step.row, step.col, rows, cols);
    const style = step.style ?? 0;
    const cells = step.cells.flatMap((inputs, row) =>
      inputs.map((input, col) => ({ row: step.row + row, col: step.col + col, input, style })),
    );

    for (const { row, col } of cells)
      this.unread_cells.delete(`${step.sheet}!${cellName(row, col)}`);

    if (step.how === "cells") {
      for (const cell of cells) {
        const { input, row, col } = cell;
        const answer = this.write_cell(handle, cell);
        this.note(answer);
        const is_formula = typeof input === "object" && input !== null && "f" in input;

        if (is_formula && (answer === REFUSED || this.engine.checkFormulaSyntax(input.f))) {
          this.unread_cells.set(`${step.sheet}!${cellName(row, col)}`, this.steps_applied);
        }
      }
    } else {
      const how = step.how === "page" ? "sparse" : step.how;
      this.note(this.write_block(how, handle, { row: step.row, col: step.col, rows, cols }, cells));
    }

    if (step.how === "page" || before === undefined) return undefined;
    return () => this.note(this.store.restoreRange(handle, step.row, step.col, before));
  }

  private modern(cells: readonly CellInput[][]): CellInput[][] {
    return cells.map((inputs) =>
      inputs.map((input) => {
        if (typeof input !== "object" || input === null || !("f" in input)) return input;
        const [f = ""] = this.module.formulasFromXlsx(this.engine, [input.f], true);
        return { f };
      }),
    );
  }

  private fill({
    op: _op,
    row,
    col,
    formula,
    rect,
    ...step
  }: Extract<Step, { op: "fill" }>): (() => void) | undefined {
    const cells = Array.from({ length: rect.rows }, (_, down) =>
      Array.from({ length: rect.cols }, (_, right) => ({
        f: this.engine.translateFormula(formula, rect.row + down - row, rect.col + right - col),
      })),
    );

    return this.write({ op: "write", ...step, row: rect.row, col: rect.col, cells });
  }

  private set_rules({ sheet, rules }: Extract<Step, { op: "rules" }>): void {
    const { handle, index } = this.sheet(sheet);
    const older = this.store as object as Partial<PackedRulesStore>;
    if (older.setConditionalRules) {
      set_packed_rules(older as PackedRulesStore, handle, rules);
      return;
    }

    const id = sheetId(index);
    const type = "conditionalFormat";
    const there = JSON.parse(this.store.sheetObjects(handle, type) ?? "[]") as { id: string }[];
    const removals = there
      .slice(rules.length)
      .map((rule) => ({ type, sheetId: id, remove: rule.id }));
    const puts = rules.map(({ condition, stop, areas }, position) => ({
      type,
      sheetId: id,
      put: {
        id: `rule-${position}`,
        areas: areas.map(
          ({ row, col, rows, cols }) =>
            `${columnName(col)}${row + 1}:${columnName(col + cols - 1)}${row + rows}`,
        ),
        priority: position + 1,
        condition,
        style: {},
        stop,
      },
    }));

    this.store.changeObjects(JSON.stringify([...puts, ...removals]), true);
  }

  private write_cell(handle: number, { row, col, input, style }: PlacedCell): unknown {
    const { store } = this;
    if (input === null) return store.clearCell(handle, row, col, style);
    if (typeof input === "number") return store.setNumber(handle, row, col, input, style);
    if (typeof input === "string") return store.setString(handle, row, col, input, style);
    if (typeof input === "boolean") return store.setBool(handle, row, col, input, style);
    if ("n" in input) return store.setNumber(handle, row, col, -0, style);
    if ("e" in input) return store.setError(handle, row, col, input.e, style);

    // The result is the cached value before the write, or NaN for a refused one.
    return Number.isNaN(store.setFormula(handle, row, col, input.f, style)) ? REFUSED : "set";
  }

  /** One block call for `cells`, which all lie in `rect`. */
  private write_block(
    how: "block" | "columns" | "sparse",
    handle: number,
    rect: Rect,
    cells: readonly PlacedCell[],
  ): number {
    const kinds = new Uint8Array(cells.length);
    const numbers = new Float64Array(cells.length);
    const texts: (string | undefined)[] = Array.from({ length: cells.length });
    const styles = new Uint32Array(cells.length);
    const offsets = new Uint32Array(cells.length);
    const formulas: [offset: number, source: string][] = [];

    for (const [order, cell] of cells.entries()) {
      const row = cell.row - rect.row;
      const col = cell.col - rect.col;
      const offset = how === "columns" ? col * rect.rows + row : row * rect.cols + col;
      const at = how === "sparse" ? order : offset;
      const { input } = cell;
      offsets[at] = offset;
      styles[at] = cell.style;
      if (input === null) kinds[at] = KIND_EMPTY;
      else if (typeof input === "number") {
        kinds[at] = KIND_NUMBER;
        numbers[at] = input;
      } else if (typeof input === "string") {
        kinds[at] = KIND_STRING;
        texts[at] = input;
      } else if (typeof input === "boolean") {
        kinds[at] = KIND_BOOL;
        numbers[at] = input ? 1 : 0;
      } else if ("n" in input) {
        kinds[at] = KIND_NUMBER;
        numbers[at] = -0;
      } else if ("e" in input) {
        kinds[at] = KIND_ERROR;
        numbers[at] = input.e;
      } else formulas.push([offset, input.f]);
    }

    formulas.sort((a, b) => a[0] - b[0]);
    const block = {
      ...rect,
      kinds,
      numbers,
      texts,
      styles,
      formulaOffsets: Uint32Array.from(formulas, ([offset]) => offset),
      formulaSources: formulas.map(([, source]) => source),
    };

    if (how === "sparse")
      return this.module.setSparseCells(this.store, handle, { ...block, offsets });
    if (how === "block") return this.module.setBlockCells(this.store, handle, block);
    return this.module.setColumnBlockCells(this.store, handle, block);
  }

  private clear(step: Extract<Step, { op: "clear" }>): (() => void) | undefined {
    const { handle } = this.sheet(step.sheet);
    const { row, col, rows, cols } = step.rect;
    const admitted = this.store.admitSourceRange(handle, row, col, row + rows - 1, col + cols - 1);
    this.note(admitted);
    // Clearing part of a spill leaves the array as it is.
    if (step.contents && !admitted) return undefined;
    const before = this.store.captureRange(handle, row, col, rows, cols);
    const cleared = this.store.clearRange(
      handle,
      row,
      col,
      row + rows - 1,
      col + cols - 1,
      step.contents,
      step.style,
    );

    this.note(cleared);
    if (!cleared || before === undefined) return undefined;
    return () => this.note(this.store.restoreRange(handle, row, col, before));
  }

  private change_axis(
    sheet: SheetState,
    axis: "rows" | "cols",
    at: number,
    delta: number,
  ): boolean {
    const { store } = this;
    const count = Math.abs(delta);

    if (axis === "rows") {
      return applied(
        delta > 0
          ? store.addRows(sheet.handle, at, count)
          : store.removeRows(sheet.handle, at, count, false),
      );
    }

    return applied(
      delta > 0
        ? store.insertCols(sheet.handle, at, count)
        : store.removeCols(sheet.handle, at, count),
    );
  }

  private resize(step: Extract<Step, { op: "insert" | "delete" }>): (() => void) | undefined {
    const sheet = this.sheet(step.sheet);
    const { axis, at, count } = step;
    const size =
      axis === "rows" ? this.store.rowCount(sheet.handle) : this.store.colCount(sheet.handle);
    if (at + (step.op === "delete" ? count : 0) > size) {
      this.note("refused: the edit runs past the sheet");
      return undefined;
    }

    const delta = step.op === "insert" ? count : -count;
    const id = sheetId(step.sheet);
    const pivots = this.pivot_edit(
      axis === "rows"
        ? { op: delta > 0 ? "addRows" : "removeRows", sheet: id, at, count }
        : delta > 0
          ? { op: "addColumns", sheet: id, at, columns: new Array(count).fill(BLANK_COLUMN) }
          : { op: "removeColumns", sheet: id, at, count },
    );

    const before = this.image();
    const changed = this.change_axis(sheet, step.axis, step.at, delta);
    this.note(changed);
    if (!changed) return undefined;
    const { sent, gone } = this.definitions.shift(step.axis, step.sheet, step.at, delta);
    for (const table of gone) this.note(this.store.removeTable(table));
    for (const table of sent) this.send_table(table);
    pivots();

    return () => {
      this.note(this.change_axis(sheet, step.axis, step.at, -delta));
      this.restore(before);
    };
  }

  private move_axis(step: Extract<Step, { op: "moveAxis" }>): (() => void) | undefined {
    const { handle } = this.sheet(step.sheet);
    const next = this.definitions.move(step.axis, step.sheet, step.from, step.count, step.to);

    if (!next) {
      this.note("refused: the move cuts a table");
      return undefined;
    }

    const move = (from: number, to: number): number =>
      step.axis === "rows"
        ? this.store.moveRows(handle, from, step.count, to, false)
        : this.store.moveCols(handle, from, step.count, to, false);
    const losses = this.store.moveLosses(
      handle,
      step.axis === "cols",
      step.from,
      step.count,
      step.to,
    );

    const lost = this.capture_triples(lost_cells(losses));
    const before = this.definitions;
    const pivots = this.pivot_edit({
      op: step.axis === "rows" ? "moveRows" : "moveColumns",
      sheet: sheetId(step.sheet),
      from: step.from,
      count: step.count,
      to: step.to,
    });

    const status = move(step.from, step.to);
    this.note(status);
    if (status !== 0) return undefined;
    this.definitions = next;
    this.send_ranges();
    pivots();

    return () => {
      this.note(move(step.to, step.from));
      this.write_captured(lost);
      this.definitions = before;
      this.send_definitions();
    };
  }

  private move_cells(step: Extract<Step, { op: "moveCells" }>): (() => void) | undefined {
    const from = rangeOf(step.sheet, step.rect);
    const to = rangeOf(step.toSheet, { ...step.rect, row: step.toRow, col: step.toCol });
    const next = this.definitions.moveBlock(from, to);

    if (!next) {
      this.note("refused: the block meets a table or cuts a name");
      return undefined;
    }

    const { row, col, rows, cols } = step.rect;
    const before = this.image();
    const status = this.store.moveCells(
      this.sheet(step.sheet).handle,
      row,
      col,
      rows,
      cols,
      this.sheet(step.toSheet).handle,
      step.toRow,
      step.toCol,
      step.shift,
    );

    this.note(status);
    if (status !== 0) return undefined;
    this.definitions = next;
    this.send_ranges();
    return () => this.restore(before);
  }

  private sort(step: Extract<Step, { op: "sort" }>): (() => void) | undefined {
    const { handle } = this.sheet(step.sheet);
    const { row, col, rows, cols } = step.rect;

    if (this.definitions.refusesSort(rangeOf(step.sheet, step.rect))) {
      this.note("refused: the sort cuts a table");
      return undefined;
    }

    const sorted = this.store.sortRowsMulti(
      handle,
      Uint32Array.from(step.keys, (key) => key.col),
      Uint8Array.from(step.keys, (key) => (key.ascending ? 1 : 0)),
      Uint32Array.from({ length: rows }, (_, offset) => row + offset),
      new Uint32Array(step.keys.length),
      [],
    );

    const order = sorted.map((source) => source - row);
    this.note([...order]);
    const losses = this.store.permuteRowsLosses(handle, row, col, cols, order);
    const lost = this.capture_triples(
      Uint32Array.from(
        [...losses].flatMap((offset) => [
          handle,
          row + Math.floor(offset / cols),
          col + (offset % cols),
        ]),
      ),
    );

    const status = this.store.permuteRows(handle, row, col, cols, order, false);
    this.note(status);
    if (status !== 0) return undefined;
    const back = this.store.rowOrderTargets(order);

    return () => {
      this.note(this.store.permuteRows(handle, row, col, cols, back, false));
      this.write_captured(lost);
    };
  }

  /** The saved cells at `[handle, row, column]` triples, for an undo to write back. */
  private capture_triples(triples: Uint32Array): Map<number, SavedCell[]> {
    const wanted = new Map<number, Set<string>>();
    for (let at = 0; at < triples.length; at += 3) {
      const handle = triples[at] ?? 0;
      const cells = wanted.get(handle) ?? new Set();
      cells.add(`${triples[at + 1]},${triples[at + 2]}`);
      wanted.set(handle, cells);
    }

    return new Map(
      [...wanted].map(([handle, cells]) => [
        handle,
        this.saved(handle).filter((cell) => cells.has(position(cell))),
      ]),
    );
  }

  private write_captured(captured: Map<number, SavedCell[]>): void {
    for (const [handle, cells] of captured) this.write_saved(handle, cells);
  }

  private write_saved(handle: number, cells: readonly SavedCell[]): void {
    if (cells.length === 0) return;
    const rect = { row: 0, col: 0, rows: 0, cols: 0 };

    for (const { row, col } of cells) {
      rect.rows = Math.max(rect.rows, row + 1);
      rect.cols = Math.max(rect.cols, col + 1);
    }

    this.note(this.write_block("sparse", handle, rect, cells));
  }

  private saved(handle: number): SavedCell[] {
    return readSaved(this.store, handle);
  }

  /** The spans of loaded rows in each column of the paged sheets, for an undo to load again. */
  private loaded_rows(): Map<number, Uint32Array[]> {
    const loaded = new Map<number, Uint32Array[]>();
    for (const { index, handle, storage } of this.liveSheets()) {
      const rows = this.store.rowCount(handle);
      if (storage !== "paged" || rows > LOADED_ROWS_LIMIT) continue;
      loaded.set(
        index,
        Array.from({ length: this.store.colCount(handle) }, (_, col) =>
          this.store.loadedSpans(handle, 0, rows, col),
        ),
      );
    }

    return loaded;
  }

  /**
   * Plans what `operation` does to the pivots, as core does before it applies
   * the operation; the result sends the changed pivots.
   */
  private pivot_edit(operation: DocumentOp): () => void {
    const sheets = this.liveSheets().map(({ index, handle, name }) => {
      const id = sheetId(index);
      return {
        id,
        name,
        rowCount: this.store.rowCount(handle),
        columns: new Array(this.store.colCount(handle)).fill(BLANK_COLUMN),
        tables: [...this.definitions.tables.values()].filter(({ range }) => range.sheet === id),
        pivots: this.definitions.pivots.get(index) ?? [],
      } as unknown as Sheet;
    });

    const plan = planPivotEdit(operation, sheets);
    const rewrites = plan ? pivotRewrites(sheets, plan) : [];

    return () => {
      for (const { owner, before, after } of rewrites) {
        const sheet = sheetIndex(owner);
        const pivots = this.definitions.pivots.get(sheet) ?? [];
        this.definitions.pivots.set(
          sheet,
          pivots.map((pivot) => (pivot.id === before.id ? after : pivot)),
        );
      }

      for (const owner of new Set(rewrites.map((rewrite) => rewrite.owner))) {
        this.note(this.send_pivots(sheetIndex(owner)));
      }
    };
  }

  image(): Image {
    const live = this.liveSheets();
    return {
      loaded: this.loaded_rows(),
      cells: new Map(live.map(({ index, handle }) => [index, this.saved(handle)])),
      sizes: new Map(
        live.map(({ index, handle }) => [
          index,
          [this.store.rowCount(handle), this.store.colCount(handle)],
        ]),
      ),
      order: [...this.order],
      names: this.sheets.map(({ name }) => name),
      definitions: this.definitions.clone(),
      marks: this.marks.read(live.map(({ handle }) => handle)),
    };
  }

  /** Writes back each cell that no longer reads as it did in `image`, then the definitions. */
  private restore(image: Image): void {
    this.definitions = image.definitions.clone();
    this.send_definitions();

    for (const [index, cells] of image.cells) {
      const { handle, live } = this.sheet(index);
      if (!live) continue;
      const current = new Map(this.saved(handle).map((cell) => [position(cell), cell] as const));
      const changed = cells.filter((cell) => !same_input(current.get(position(cell)), cell));
      for (const cell of cells) current.delete(position(cell));
      for (const { row, col } of current.values()) this.store.clearCell(handle, row, col, 0);
      this.write_saved(handle, changed);
      this.load_again(handle, image.loaded.get(index) ?? []);
    }
  }

  /** Clears each cell that was loaded and is not any more, which loads it as an empty cell. */
  private load_again(handle: number, columns: readonly Uint32Array[]): void {
    for (const [col, spans] of columns.entries()) {
      for (let at = 0; at < spans.length; at += 2) {
        for (let row = spans[at] ?? 0; row < (spans[at + 1] ?? 0); row++) {
          if (this.store.cellState(handle, row, col) === CELL_STATE_UNLOADED) {
            this.store.clearCell(handle, row, col, 0);
          }
        }
      }
    }
  }

  private remove_sheet(index: number): (() => void) | undefined {
    const sheet = this.sheet(index);
    if (!sheet.live) return undefined;
    const pivots = this.pivot_edit({ op: "removeSheet", sheet: sheetId(index) });
    const before = this.image();
    const removed = this.store.removeSheet(sheet.handle);
    this.note(removed);
    if (!removed) return undefined;
    sheet.live = false;
    sheet.removed = before;
    this.order = this.order.filter((other) => other !== index);
    this.definitions.dropSheet(index);
    pivots();
    return () => this.revive(sheet, before);
  }

  private restore_removed(index: number): (() => void) | undefined {
    const sheet = this.sheet(index);
    const { removed } = sheet;
    if (sheet.live || !removed) return undefined;
    const definitions = this.definitions.clone();

    for (const [key, entry] of removed.definitions.names) {
      if (!definitions.names.has(key)) definitions.names.set(key, entry);
    }

    for (const [id, table] of removed.definitions.tables) {
      if (sheetIndex(table.range.sheet) === index) definitions.tables.set(id, table);
    }

    const pivots = removed.definitions.pivots.get(index);
    if (pivots) definitions.pivots.set(index, pivots);
    const cells = removed.cells.get(index) ?? [];
    this.revive(sheet, {
      ...removed,
      cells: new Map([[index, cells]]),
      order: [...this.order, index],
      definitions,
    });

    return () => {
      this.remove_sheet(index);
    };
  }

  /** Adds a removed sheet back under its handle, with its cells and definitions. */
  private revive(sheet: SheetState, image: Image): void {
    const [rows, cols] = image.sizes.get(sheet.index) ?? [1, 1];
    this.allocate(sheet.name, rows, cols, sheet.storage);
    this.store.reviveSheet(sheet.handle);
    this.note(this.store.setSheetName(sheet.handle, sheetId(sheet.index), sheet.name));
    sheet.live = true;
    this.order = [...image.order];
    this.note(this.store.setSheetOrder(this.handles(this.order)));
    this.restore(image);
    this.marks.restore([sheet.handle], image.marks);
  }

  private rename_sheet(step: Extract<Step, { op: "renameSheet" }>): (() => void) | undefined {
    const sheet = this.sheet(step.sheet);
    const previous = sheet.name;
    const before = this.image();
    const rename = (name: string): boolean => {
      const renamed = this.store.renameSheet(sheet.handle, sheetId(sheet.index), name);
      if (renamed) sheet.name = name;
      this.note(renamed);
      return renamed;
    };

    if (!rename(step.name)) return undefined;
    return () => {
      rename(previous);
      this.restore(before);
    };
  }

  private order_sheets(order: readonly number[]): (() => void) | undefined {
    const live = order.filter((index) => this.sheets[index]?.live);
    const previous = this.order;
    const before = this.image();
    const ordered = this.store.setSheetOrder(this.handles(live));
    this.note(ordered);
    if (!ordered) return undefined;
    this.order = live;

    return () => {
      this.order = previous;
      this.note(this.store.setSheetOrder(this.handles(previous)));
      this.restore(before);
    };
  }

  private define(
    step: Extract<
      Step,
      { op: "name" | "removeName" | "table" | "removeTable" | "pivots" | "model" }
    >,
  ): (() => void) | undefined {
    const before = this.image();
    const { definitions } = this;
    let accepted: boolean;

    if (step.op === "name") {
      const target =
        "formula" in step.target
          ? step.target
          : { range: rangeOf(step.target.sheet, step.target.rect) };
      const entry = { name: step.name, scope: step.scope, target };
      accepted = this.send_name(entry);
      if (accepted) definitions.setName(entry);
    } else if (step.op === "removeName") {
      accepted = this.store.removeNamedRange(step.name, this.scope(step.scope));
      if (accepted) definitions.removeName(step.name, step.scope);
    } else if (step.op === "table") {
      const { op: _op, sheet, rect, ...table } = step;
      const previous = definitions.tables.get(step.id);
      definitions.tables.set(step.id, { ...table, range: rangeOf(sheet, rect) });
      accepted = this.send_table(step.id);
      if (!accepted && previous) definitions.tables.set(step.id, previous);
      else if (!accepted) definitions.tables.delete(step.id);
    } else if (step.op === "removeTable") {
      const table = definitions.tables.get(step.id);
      const pivots = this.pivot_edit({
        op: "removeTable",
        sheet: table?.range.sheet ?? "",
        tableId: step.id,
      });

      accepted = this.store.removeTable(step.id);
      definitions.tables.delete(step.id);
      pivots();
    } else if (step.op === "pivots") {
      definitions.pivots.set(step.sheet, step.pivots);
      accepted = this.send_pivots(step.sheet);
    } else {
      definitions.model = step.model;
      accepted = this.send_model();
    }

    this.note(accepted);
    if (!accepted) return undefined;

    return () => {
      this.remove_added(before.definitions);
      this.restore(before);
    };
  }

  /** Removes the definitions that `kept` does not have, before `restore` sends the rest. */
  private remove_added(kept: Definitions): void {
    for (const [key, { name, scope }] of this.definitions.names) {
      if (!kept.names.has(key)) this.note(this.store.removeNamedRange(name, this.scope(scope)));
    }

    for (const id of this.definitions.tables.keys()) {
      if (!kept.tables.has(id)) this.note(this.store.removeTable(id));
    }

    for (const sheet of this.definitions.pivots.keys()) {
      if (!kept.pivots.has(sheet)) kept.pivots.set(sheet, []);
    }

    if (this.definitions.model && !kept.model) kept.model = { relationships: [] };
  }

  private scope(scope: number | null): number {
    return scope === null ? WORKBOOK_SCOPE : this.sheet(scope).handle;
  }

  private send_name({ name, scope, target }: Parameters<Definitions["setName"]>[0]): boolean {
    if ("formula" in target) return this.set_name(name, scope, target.formula, [-1, 0, 0, 0, 0]);

    const { sheet, start, end } = target.range;
    const { handle } = this.sheet(sheetIndex(sheet));
    return this.set_name(name, scope, "", [handle, start.row, start.col, end.row, end.col]);
  }

  /** Engines up to 0.8 set one name per call, a formula or a range. */
  private set_name(
    name: string,
    scope: number | null,
    formula: string,
    range: [sheet: number, top: number, left: number, bottom: number, right: number],
  ): boolean {
    const place = this.scope(scope);
    if ("setNames" in this.store) {
      return this.store.setNames([name, formula], Int32Array.of(place, ...range)).length === 0;
    }

    const older = this.store as OneNameStore;
    return formula === ""
      ? older.setNamedRange(name, place, ...range)
      : older.setNamedFormula(name, place, formula);
  }

  /** After a restore only the engine knows whether it still has the table, so both are tried. */
  private send_table(id: string): boolean {
    return this.set_table(id, false) || this.set_table(id, true);
  }

  private set_table(id: string, is_new: boolean): boolean {
    const table = this.definitions.tables.get(id);
    if (!table) return false;
    const { start, end, sheet } = table.range;

    return this.store.setTable(
      id,
      table.name,
      this.sheet(sheetIndex(sheet)).handle,
      start.row,
      start.col,
      end.row,
      end.col,
      table.header,
      table.totals,
      table.columns.map((column) => `${id}.${column}`),
      table.columns,
      false,
      is_new,
    );
  }

  private send_pivots(sheet: number): boolean {
    const { handle } = this.sheet(sheet);
    const payload = encodePivotPayload(
      this.definitions.pivots.get(sheet) ?? [],
      (id) => {
        const source = this.sheets[sheetIndex(id)];
        return source?.live ? source.handle : undefined;
      },
      true,
    );

    return this.store.setPivots(handle, payload.numbers, payload.strings);
  }

  private readonly slop_data_model = new SlopDataModel();

  private send_model(): boolean {
    const model = this.definitions.model;
    // An engine before 0.9.0 takes five strings for each relationship, measure and column.
    if ("setRelationships" in this.store) {
      const engine = this.store as {
        setRelationships(strings: string[], inactive: Uint32Array): boolean;
      };
      const relationships = model?.relationships ?? [];
      const inactive = relationships.flatMap((one, at) => (one.active === false ? [at] : []));
      return engine.setRelationships(
        [
          ...relationships.flatMap(({ id, from, to }) => [
            id,
            from.table,
            from.column,
            to.table,
            to.column,
          ]),
          ...(model?.measures ?? []).flatMap((one) => [
            one.id,
            one.table,
            one.formula,
            "",
            one.name,
          ]),
          ...(model?.calculatedColumns ?? []).flatMap((one) => [
            one.id,
            one.table,
            one.formula,
            "\0",
            one.name,
          ]),
          ...(model?.dateTables ?? []).flatMap((one) => [
            one.table,
            one.table,
            one.column,
            "\u0001",
            "",
          ]),
        ],
        new Uint32Array(inactive),
      );
    }
    return this.slop_data_model.send(this.store, model, []);
  }

  /** The definitions a host sends again after a move: its ranges, which the engine does not move. */
  private send_ranges(): void {
    for (const entry of this.definitions.names.values()) {
      if ("range" in entry.target) this.note(this.send_name(entry));
    }

    for (const id of this.definitions.tables.keys()) this.note(this.send_table(id));
  }

  private send_definitions(): void {
    for (const entry of this.definitions.names.values()) this.note(this.send_name(entry));
    for (const id of this.definitions.tables.keys()) this.note(this.send_table(id));
    if (this.definitions.model) this.note(this.send_model());

    for (const sheet of this.definitions.pivots.keys()) {
      if (this.sheet(sheet).live) this.note(this.send_pivots(sheet));
    }
  }

  /** Moves the workbook into a new store by its memory state, as a memory release does. */
  private transfer(): void {
    const next = this.engine.CellStore.importMemoryState(this.store.exportMemoryState());
    this.store.free();
    this.store = next;
    this.store.setRecalculationTracking(true);
    // The memory state leaves out the data model and the pivots; the host sends them again.
    if (this.definitions.model) this.note(this.send_model());

    for (const [sheet, pivots] of this.definitions.pivots) {
      if (pivots.length > 0) this.note(this.send_pivots(sheet));
    }

    this.commit(false);
    // A range snapshot belongs to the store that made it.
    this.undo_stack = [];
    this.redo_stack = [];
  }

  preview(sheet: number, row: number, col: number, formula: string): string {
    const fields = new Float64Array(PREVIEW_FIELDS);
    const text = this.store.previewFormula(
      Uint32Array.of(this.sheet(sheet).handle, row, col),
      formula,
      fields,
    );

    return `${[...fields].join(" ")} ${text === undefined ? "" : textFact(text)}`;
  }

  private query(query: Query): string {
    const { store } = this;
    const { handle } = this.sheet(query.sheet);
    const every_col = Uint32Array.from({ length: store.colCount(handle) }, (_, col) => col);

    switch (query.kind) {
      case "search":
        return store
          .search(handle, every_col, query.text, true, query.whole, query.formulas)
          .join(" ");
      case "filter":
        return store
          .filterRowsMulti(
            handle,
            Uint32Array.of(query.col),
            Uint8Array.of(FILTER_CUSTOM),
            Uint8Array.of(0),
            Float64Array.of(0),
            Uint32Array.of(0),
            Uint32Array.of(1),
            new Float64Array(),
            [query.criterion],
          )
          .join(" ");
      case "order":
        return store
          .sortRowsMulti(
            handle,
            Uint32Array.from(query.cols),
            Uint8Array.from(query.ascending),
            new Uint32Array(),
            new Uint32Array(query.cols.length),
            [],
          )
          .join(" ");
      case "distinct": {
        const column = store.distinctValues(handle, query.col, QUERY_LIMIT);
        const result = [column.takeKinds(), column.takeNumbers()].map((part) => part.join(" "));
        const texts = column.takeTexts();
        column.free();
        return [...result, JSON.stringify(texts)].join("; ");
      }
      case "aggregate":
        return String(store.aggregate(handle, query.col, query.operation));
      case "region":
        return store.currentRegion(handle, query.row, query.col).join(" ");
      case "edge":
        return String(store.dataEdge(handle, query.row, query.col, query.down, query.right));
    }
  }

  observe(): Observation {
    const observation: Observation = {
      values: {},
      spills: {},
      formats: {},
      blocked: {},
      saved: {},
      names: {},
      pivots: {},
      circular: {},
      changed: this.report.facts(),
      returns: {},
    };

    for (const [index, value] of this.returns.entries()) observation.returns[index] = value;
    for (const sheet of this.liveSheets()) this.observe_sheet(sheet, observation);

    for (const [key, { name, scope }] of this.definitions.names) {
      const source = this.store.namedFormulaSource(name, this.scope(scope));
      if (source !== undefined) observation.names[key] = source;
    }

    const loops = this.store.circularReferences();
    for (let at = 0; at < loops.length;) {
      const count = loops[at] ?? 0;
      const cells = Array.from({ length: count }, (_, offset) => {
        const [handle = 0, row = 0, col = 0] = loops.subarray(at + 1 + offset * 3);
        return `${this.index_of(handle)}!${cellName(row, col)}`;
      });

      observation.circular[cells[0] ?? ""] = cells.join(" ");
      at += 1 + count * 3;
    }

    return observation;
  }

  /**
   * A cell a step wrote outside its sheet, or a formula that is missing though
   * the engine didn't refuse it. Such cells read as empty in every build, which
   * looks like agreement.
   */
  notStored(step: Step): string | undefined {
    if (step.op !== "write") return undefined;
    // The engine also calls a cell outside the sheet refused, so the place is checked first.
    const refused = this.returns.includes(REFUSED);
    const { handle, live } = this.sheet(step.sheet);
    if (!live) return `a write to sheet ${step.sheet}, which is gone`;

    for (const [down, inputs] of step.cells.entries()) {
      for (const [right, input] of inputs.entries()) {
        if (input === null) continue;
        const [row, col] = [step.row + down, step.col + right];
        const place = `${step.sheet}!${cellName(row, col)}`;
        if (!this.has_cells(handle, row + 1, col + 1)) return `${place} lies outside its sheet`;
        const is_formula = typeof input === "object" && "f" in input;
        if (is_formula && !refused && this.store.formulaSource(handle, row, col) === undefined) {
          return `the formula in ${place} was not stored`;
        }
      }
    }

    return undefined;
  }

  /** Why an area can't be read whole. */
  notReadable({ sheet: index, rect }: ReadArea): string | undefined {
    const { handle, live } = this.sheet(index);
    if (!live) return `an area on sheet ${index}, which is gone`;
    if (this.has_cells(handle, rect.row + rect.rows, rect.col + rect.cols)) return undefined;
    return `the area of ${rect.rows} by ${rect.cols} at ${index}!${cellName(rect.row, rect.col)} reaches past its sheet`;
  }

  /** What an earlier step should have done and didn't. */
  private not_done(): string | undefined {
    if (this.refused_edit !== undefined) return `the edit ${this.refused_edit} was refused`;
    const earlier = [...this.unread_cells].find(([, step]) => step < this.steps_applied);
    return earlier && `the formula in ${earlier[0]} can't be read`;
  }

  private has_cells(handle: number, rows: number, cols: number): boolean {
    return rows <= this.store.rowCount(handle) && cols <= this.store.colCount(handle);
  }

  readArea({ sheet: index, rect }: ReadArea): AreaReading {
    const sheet = this.sheet(index);
    const refused = this.returns.includes(REFUSED);
    const { store } = this;
    const values: Facts = {};
    readWindow(store, sheet, rect, values, {});
    const spills: Facts = {};
    readRanges(store.spillRanges(sheet.handle), sheet, spills);
    const spill = spills[`${index}!${cellName(rect.row, rect.col)}`];
    const not_done = this.not_done();

    return {
      values,
      refused,
      ...(spill === undefined ? {} : { spill }),
      ...(not_done === undefined ? {} : { notDone: not_done }),
    };
  }

  /** Whether every cell of `sheet` is loaded, as it is in one that isn't paged. */
  isLoaded({ handle }: SheetState): boolean {
    const { store } = this;
    const [rows, cols] = [store.rowCount(handle), store.colCount(handle)];
    return rows === 0 || cols === 0 || store.rangeFullyLoaded(handle, 0, 0, rows - 1, cols - 1);
  }

  private observe_sheet(sheet: SheetState, observation: Observation): void {
    const { store } = this;
    const { index, handle } = sheet;
    const saved = this.saved(handle);

    for (const cell of saved) {
      const style = cell.style === 0 ? "" : ` (style ${cell.style})`;
      observation.saved[`${index}!${cellName(cell.row, cell.col)}`] = inputFact(cell.input) + style;
    }

    const loaded = this.isLoaded(sheet) ? "" : `, ${store.pagedStats(handle)[1]} cells loaded`;
    observation.saved[`${index}`] =
      `${store.rowCount(handle)} rows, ${store.colCount(handle)} columns${loaded}`;
    const filled = readRanges(store.spillRanges(handle), sheet, observation.spills);

    if (this.definitions.pivots.has(index)) {
      filled.push(...this.observe_pivots(sheet, observation.pivots));
    }

    const { values, formats } = observation;
    if (!readValues(store, sheet, saved, filled, this.window, values, formats)) {
      this.partlyRead += 1;
    }
    for (const [label, value] of Object.entries(values)) {
      if (value === "#SPILL!") observation.blocked[label] = value;
    }
    // A cell of a page that is not loaded shows an error nobody entered; `saved` counts those cells.
    for (const [label, value] of Object.entries(observation.values)) {
      if (value === "#GETTING_DATA" && !(label in observation.saved))
        delete observation.values[label];
    }
  }

  private observe_pivots(sheet: ReadableSheet, facts: Facts): Rect[] {
    const status = this.store.pivotStatus(sheet.handle);
    const extents = this.store.pivotExtents(sheet.handle);
    const outputs: Rect[] = [];

    for (let at = 0, pivot = 0; at < status.length; at += 8, pivot++) {
      const [error, row = 0, col = 0, rows = 0, cols = 0, ...layout] = status.subarray(at, at + 8);
      facts[`${sheet.index} pivot ${pivot}`] =
        `error ${error}, ${rows}x${cols} at ${cellName(row, col)}, layout ${layout.join(" ")}, end ${extents.subarray(pivot * 2, pivot * 2 + 2).join(" ")}`;
      if (rows > 0 && cols > 0) outputs.push({ row, col, rows, cols });
    }

    return outputs;
  }

  /**
   * The same workbook in a new store: its saved cells and definitions, in
   * `storage` or as each sheet is kept now. Loads the cells as a file's.
   */
  rebuilt(storage?: Storage): CaseDriver {
    const next = new CaseDriver(this.module, this.engine, this.window);
    const image = this.image();
    next.store.beginPageLoad();

    for (const sheet of this.sheets) {
      const { index, name } = sheet;
      const size = image.sizes.get(index);
      const kept = storage ?? sheet.storage;
      // A sheet that is not live keeps its place in the list, and nothing in the store.
      const handle = size ? next.allocate(name, size[0], size[1], kept) : NO_HANDLE;
      next.sheets.push({ index, handle, name, storage: kept, live: size !== undefined });
      if (!size) continue;
      next.store.setSheetName(handle, sheetId(index), name);
      next.marks.track(sheetId(index), handle);
    }

    next.order = [...this.order];
    next.store.setSheetOrder(next.handles(next.order));
    next.definitions = image.definitions;
    next.send_definitions();

    for (const { index, handle, live, storage: kept } of next.sheets) {
      if (!live) continue;
      if (kept === "paged") next.load_blanks(handle, image.sizes.get(index) ?? [0, 0]);
      next.write_saved(handle, image.cells.get(index) ?? []);
    }

    next.marks.restore(next.live_handles(), image.marks);
    next.commit(false);
    return next;
  }

  /** Loads every cell of a paged sheet as empty, so no formula waits for a page. */
  private load_blanks(handle: number, [rows, cols]: [number, number]): void {
    const cells = Array.from({ length: rows * cols }, (_, offset) => ({
      row: Math.floor(offset / cols),
      col: offset % cols,
      input: null,
      style: 0,
    }));

    this.write_block("sparse", handle, { row: 0, col: 0, rows, cols }, cells);
  }

  free(): void {
    this.store.free();
  }
}

/** Whether an edit was applied. Builds before 0.9.0 say so; later ones return the formulas it lost. */
function applied(result: boolean | LostFormulas | undefined): boolean {
  if (typeof result === "object") result.free();

  return Boolean(result);
}

/** The formula cells that a move back doesn't restore. Builds before 0.9.0 return them directly. */
function lost_cells(losses: Uint32Array | MoveLosses): Uint32Array {
  if (losses instanceof Uint32Array) return losses;

  const cells = losses.cells();
  losses.free();

  return cells;
}

function set_packed_rules(
  older: PackedRulesStore,
  handle: number,
  rules: readonly ConditionalRule[],
): void {
  const corners = ({ row, col, rows, cols }: Rect) => [row, col, row + rows - 1, col + cols - 1];
  const bounds = rules.flatMap(({ areas }) => {
    const each = areas.map(corners);
    return [0, 1, 2, 3].map((side) =>
      (side < 2 ? Math.min : Math.max)(...each.map((corner) => corner[side] ?? 0)),
    );
  });
  const packed = rules.map(({ condition }) => {
    if ("formula" in condition) return { kind: 6, number: 0, text: condition.formula };
    if ("cellValue" in condition) {
      return { kind: 0, number: condition.cellValue.greater, text: "" };
    }

    return { kind: 9, number: 0, text: "" };
  });

  older.setConditionalRules(
    handle,
    Uint8Array.from(packed, ({ kind }) => kind),
    Uint32Array.from(bounds),
    Float64Array.from(packed, ({ number }) => number),
    packed.map(({ text }) => text),
    Uint8Array.from(rules, ({ stop }) => (stop ? 2 : 0)),
    new Float64Array(),
    [],
    // A rule over one area is sent by its bounds alone.
    Uint32Array.from(
      rules.flatMap(({ areas }) =>
        areas.length === 1 ? [0] : [areas.length, ...areas.flatMap(corners)],
      ),
    ),
  );
}
