import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

import type * as Controllers from "../../packages/core/src/document-controller.js";
import type * as Grids from "../../packages/core/src/grid.js";
import type { SheetwriteStore } from "../../packages/core/src/store.js";
import type * as Stores from "../../packages/core/src/store.js";
import type * as Registry from "../../packages/core/src/store/engine-registry.js";
import { ERROR_SENTINELS } from "../../packages/core/src/store/wire-tags.js";
import type {
  ApplyTransactionResult,
  CellErrorCode,
  CellValue,
  Column,
  DocumentOp,
  PivotDefinition,
  Range,
  SheetSnapshot,
} from "../../packages/core/src/types.js";
import { readWindow } from "./observe.js";
import { type CellsShape, partOperations } from "./sheet-parts.js";
import type { CellInput, Facts, Rect, Step } from "./types.js";

/** Cells of a sheet read after each step; generated sheets are smaller. */
const ROWS_READ = 80;
const COLS_READ = 24;
/** A sheet every workbook starts with, because the cases add and remove their own. */
const FIRST_SHEET = "first";

/** Lists of a saved sheet that core looks up by cell or id, so their order means nothing. */
const UNORDERED = ["hyperlinks", "merges", "notes", "protectedRanges", "validationRules"] as const;

/** The parts of a core package that keep a workbook, without a grid on a page. */
export interface CoreModules {
  /** Starts the engine, again after a crash has stopped it. */
  start: () => Promise<void>;
  DocumentController: typeof Controllers.DocumentController;
  SheetwriteStore: typeof Stores.SheetwriteStore;
  storeEngine: typeof Registry.storeEngine;
  /** Found with the first part a case adds. */
  cellsShape?: CellsShape;
}

/** Loads the core package in `folder`, whose own `node_modules` holds its engine. */
export async function loadCore(folder: string): Promise<CoreModules> {
  // The package to compare is chosen on the command line, so its modules can't be imported by name.
  const load = (file: string) => import(pathToFileURL(resolve(folder, "dist", file)).href);
  const [grid, controllers, stores, registry] = (await Promise.all([
    load("grid.js"),
    load("document-controller.js"),
    load("store.js"),
    load(join("store", "engine-registry.js")),
  ])) as [typeof Grids, typeof Controllers, typeof Stores, typeof Registry];

  return {
    start: () => grid.initSheetwrite(),
    DocumentController: controllers.DocumentController,
    SheetwriteStore: stores.SheetwriteStore,
    storeEngine: registry.storeEngine,
  };
}

/** What a person sees and what a save holds. */
export interface CoreState {
  values: Facts;
  saved: Facts;
  /** The rows each sorted or filtered sheet shows, from top to bottom. */
  view: Facts;
}

/** A saved sheet as text, the same for any order of the lists above. */
function sheet_text(sheet: Omit<SheetSnapshot, "cells">): string {
  const sorted = UNORDERED.flatMap((key) => {
    const items = sheet[key]?.map((item) => JSON.stringify(item)).sort();
    return items ? [[key, items]] : [];
  });

  return JSON.stringify({ ...sheet, ...Object.fromEntries(sorted) });
}

/** A saved sheet as text, the same for any order of the lists above. */
function sheet_text(sheet: Omit<SheetSnapshot, "cells">): string {
  const sorted = UNORDERED.flatMap((key) => {
    const items = sheet[key]?.map((item) => JSON.stringify(item)).sort();
    return items ? [[key, items]] : [];
  });

  return JSON.stringify({ ...sheet, ...Object.fromEntries(sorted) });
}

function new_columns(count: number, prefix: string): Column[] {
  return Array.from({ length: count }, (_, index) => ({
    key: `${prefix}${index}`,
    header: `${prefix}${index}`,
    width: 80,
    type: "text",
  }));
}

function value_of(input: Exclude<CellInput, null>): CellValue {
  if (typeof input !== "object") return { kind: "literal", value: input };
  if ("f" in input) return { kind: "formula", src: input.f };
  if ("n" in input) return { kind: "literal", value: -0 };
  return { kind: "error", error: (ERROR_SENTINELS[input.e] ?? "#VALUE!") as CellErrorCode };
}

/** Generated pivots and links name the sheets like this. */
function sheet_id(index: number): string {
  return `s${index}`;
}

function range_of(sheet: number, { row, col, rows, cols }: Rect): Range {
  return {
    sheet: sheet_id(sheet),
    start: { row, col },
    end: { row: row + rows - 1, col: col + cols - 1 },
  };
}

/** Drives core's own document, with its own undo, through the steps of a generated case. */
export class CoreDriver {
  readonly store: SheetwriteStore;
  private readonly controller: Controllers.DocumentController;
  private readonly rejected: string[] = [];
  /** What this document tells the others: the operations of each edit, undo and redo. */
  readonly sent: DocumentOp[][] = [];
  private sheets = 0;
  private columns_made = 0;

  constructor(private readonly core: CoreModules) {
    this.store = new core.SheetwriteStore({
      activeSheet: FIRST_SHEET,
      sheets: [{ id: FIRST_SHEET, name: "First", rowCount: 5, columns: new_columns(3, "first") }],
    });
    this.controller = new core.DocumentController({
      store: this.store,
      readOnly: () => false,
      epoch: () => 0,
      materializeVirtualColumns: (patches) => patches,
      onMutationRejected: (issues) => this.rejected.push(issues[0]?.kind ?? "rejected"),
      onHistoryApplied: (patches) => this.sent.push([...patches]),
    });
  }

  get canUndo(): boolean {
    return this.controller.canUndo;
  }

  get canRedo(): boolean {
    return this.controller.canRedo;
  }

  /** Applies a step and says how core answered; undefined for a step core has no operation for. */
  apply(step: Step): string | undefined {
    this.rejected.length = 0;

    if (step.op === "undo" || step.op === "redo") {
      const possible = step.op === "undo" ? this.canUndo : this.canRedo;
      if (step.op === "undo") this.controller.undo();
      else this.controller.redo();
      return possible ? (this.rejected[0] ?? "applied") : "nothing to do";
    }

    return this.answer(step, (patches) => this.controller.commit(patches, "api"));
  }

  /** Applies a step as another person's edit, which this document's undo must leave alone. */
  applyRemote(step: Step): string | undefined {
    this.rejected.length = 0;
    return this.answer(step, (patches) => this.controller.applyRemoteOperations(patches));
  }

  /** Takes over what another copy of the document sent. */
  receive(operations: readonly DocumentOp[]): string {
    return this.controller.applyRemoteOperations(operations).status;
  }

  private answer(
    step: Step,
    commit: (patches: DocumentOp[]) => ApplyTransactionResult,
  ): string | undefined {
    if (!this.has_sheets(step)) return "refused: no such sheet";
    const patches = this.operations(step);
    if (patches === undefined || typeof patches === "string") return patches;
    if (patches.length === 0) return "nothing to do";
    const result = commit(patches);
    if (result.status !== "applied") return `${result.status} ${this.rejected[0] ?? ""}`;
    this.sent.push([...result.transaction.patches]);
    return "applied";
  }

  observe(store = this.store): CoreState {
    const state: CoreState = { values: {}, saved: {}, view: {} };
    const { sheets, workbook } = store.exportSnapshot();
    // Names are looked up, never listed in the order they were made.
    const { namedRanges: names = [], ...settings } = workbook;
    state.saved.workbook = JSON.stringify(settings);
    for (const name of names) {
      state.saved[`name ${name.scope ?? ""}!${name.name}`] = JSON.stringify(name);
    }

    for (const { cells, ...sheet } of sheets) {
      state.saved[sheet.id] = sheet_text(sheet);
      state.saved[`${sheet.id} cells`] = JSON.stringify(cells);

      if (store.hasView(sheet.id)) {
        const shown = Array.from({ length: store.viewRowCount(sheet.id) }, (_, view_row) =>
          store.dataRowAt(sheet.id, view_row),
        );

        state.view[sheet.id] = shown.join(" ");
      }

      const rows = Math.min(sheet.rowCount, ROWS_READ);
      const cols = Math.min(sheet.columns.length, COLS_READ);
      if (rows === 0 || cols === 0) continue;

      // Core gives an error result as its text, so only the engine tells it from the same text.
      const engine = store["engine"];
      const read = { index: sheet.id, handle: engine.sheets.handleOf(sheet.id) };
      readWindow(engine["wasm"], read, { row: 0, col: 0, rows, cols }, state.values, {});
    }

    // A save is JSON, which has no -0.
    for (const [where, fact] of Object.entries(state.values)) {
      if (fact === "-0") state.values[where] = "0";
    }

    return state;
  }

  /** What a workbook opened from this one's save shows, and saves again. */
  reloaded(): CoreState {
    const copy = this.core.SheetwriteStore.fromSnapshot(
      JSON.parse(JSON.stringify(this.store.exportSnapshot())),
    );

    try {
      return this.observe(copy);
    } finally {
      copy.dispose();
    }
  }

  free(): void {
    this.controller.destroy();
    this.store.dispose();
  }

  /** Tries a protected range in a document of its own. */
  private cells_shape(): CellsShape {
    const rect = { row: 0, col: 0, rows: 1, cols: 1 };
    const part = { kind: "protection" as const, id: "probe", rect };

    for (const shape of ["ranges", "range"] as const) {
      const probe = new CoreDriver(this.core);
      try {
        const patches = partOperations(FIRST_SHEET, part, shape);
        const { status } = probe.controller.commit(patches, "api");
        const [sheet] = probe.store.exportSnapshot().sheets;
        if (status === "applied" && sheet?.protectedRanges?.length === 1) return shape;
      } catch {
        // This build doesn't take the shape.
      } finally {
        probe.free();
      }
    }

    throw new Error("core takes a protected range in neither shape");
  }

  /** Whether the sheets a step names are there; a case can go on after an undo took one away. */
  private has_sheets(step: Step): boolean {
    if (!("sheet" in step)) return true;
    const ids = new Set(this.store.exportSnapshot().sheets.map(({ id }) => id));
    const named = "toSheet" in step ? [step.sheet, step.toSheet] : [step.sheet];
    return named.every((sheet) => ids.has(sheet_id(sheet)));
  }

  private operations(step: Step): DocumentOp[] | string | undefined {
    switch (step.op) {
      case "sheet":
        return [{ op: "addSheet", sheet: this.new_sheet(step.name, step.rows, step.cols) }];
      case "write":
        return this.write(step);
      case "clear": {
        const { contents, style } = step;
        return [{ op: "clearRange", range: range_of(step.sheet, step.rect), contents, style }];
      }
      case "insert":
        return this.insert(step);
      case "delete": {
        const { at, count } = step;
        const sheet = sheet_id(step.sheet);
        return [{ op: step.axis === "rows" ? "removeRows" : "removeColumns", sheet, at, count }];
      }
      case "moveAxis": {
        const { from, count, to } = step;
        const sheet = sheet_id(step.sheet);
        return [{ op: step.axis === "rows" ? "moveRows" : "moveColumns", sheet, from, count, to }];
      }
      case "moveCells": {
        const to = { sheet: sheet_id(step.toSheet), row: step.toRow, col: step.toCol };
        const range = range_of(step.sheet, step.rect);
        return [{ op: "moveCells", range, to, ...(step.shift ? { shift: true } : {}) }];
      }
      case "part":
        this.core.cellsShape ??= this.cells_shape();
        return partOperations(sheet_id(step.sheet), step.part, this.core.cellsShape);
      case "sort":
        return this.sort(step);
      case "removeSheet":
        return [{ op: "removeSheet", sheet: sheet_id(step.sheet) }];
      case "renameSheet":
        return [{ op: "renameSheet", sheet: sheet_id(step.sheet), name: step.name }];
      case "name": {
        const { target } = step;
        const scope = step.scope === null ? {} : { scope: sheet_id(step.scope) };
        const refers =
          "formula" in target
            ? { formula: target.formula }
            : { range: range_of(target.sheet, target.rect) };
        return [{ op: "setNamedRange", namedRange: { name: step.name, ...scope, ...refers } }];
      }
      case "removeName": {
        const scope = step.scope === null ? {} : { scope: sheet_id(step.scope) };
        return [{ op: "removeNamedRange", name: step.name, ...scope }];
      }
      case "table":
        return this.add_table(step);
      case "removeTable":
        return this.remove_table(step.id);
      case "pivots":
        return this.set_pivots(sheet_id(step.sheet), step.pivots);
      case "iterate": {
        const { enabled: iterate, iterations: max_iterations, change: max_change } = step;
        return [
          {
            op: "setCalculation",
            calculation: { iterate, maxIterations: max_iterations, maxChange: max_change },
          },
        ];
      }
      // Core has no single operation for the other steps; a case goes on without them.
      default:
        return undefined;
    }
  }

  private new_sheet(name: string, rows: number, cols: number): SheetSnapshot {
    const id = sheet_id(this.sheets++);
    const order = this.store.exportSnapshot().sheets.length;
    return { id, name, order, rowCount: rows, columns: new_columns(cols, `${id}c`), cells: [] };
  }

  private write({ sheet, row, col, cells }: Extract<Step, { op: "write" }>): DocumentOp[] {
    const range = range_of(sheet, { row, col, rows: cells.length, cols: cells[0]?.length ?? 0 });
    const filled = cells.flatMap((line, down) =>
      line.flatMap((input, right) =>
        input === null ? [] : [{ rowOffset: down, colOffset: right, value: value_of(input) }],
      ),
    );

    return [
      { op: "clearRange", range, contents: true, style: false },
      ...(filled.length > 0 ? [{ op: "setRange" as const, range, cells: filled }] : []),
    ];
  }

  private insert({ axis, sheet, at, count }: Extract<Step, { op: "insert" }>): DocumentOp[] {
    if (axis === "rows") return [{ op: "addRows", sheet: sheet_id(sheet), at, count }];
    const columns = new_columns(count, `new${this.columns_made++}c`);
    return [{ op: "addColumns", sheet: sheet_id(sheet), at, columns }];
  }

  private sort({ sheet, rect, keys }: Extract<Step, { op: "sort" }>): DocumentOp[] | string {
    const plan = this.core
      .storeEngine(this.store)
      ?.sortRangePlan(range_of(sheet, rect), keys, false);
    if (plan?.kind === "refused") return `refused: ${plan.message}`;
    return plan?.kind === "unchanged" || plan === undefined ? [] : [...plan.operations];
  }

  private add_table(step: Extract<Step, { op: "table" }>): DocumentOp[] {
    const { id, name, sheet, rect, header, totals } = step;
    const columns = step.columns.map((column, index) => ({ id: `${id}-${index}`, name: column }));
    const range = range_of(sheet, rect);
    return [
      { op: "addTable", table: { id, name, range, columns, headerRow: header, totalsRow: totals } },
    ];
  }

  private remove_table(id: string): DocumentOp[] {
    const { sheets } = this.store.exportSnapshot();
    const owner = sheets.find(({ tables = [] }) => tables.some((table) => table.id === id));
    return owner ? [{ op: "removeTable", sheet: owner.id, tableId: id }] : [];
  }

  private set_pivots(sheet: string, pivots: readonly PivotDefinition[]): DocumentOp[] {
    const kept = new Set(pivots.map(({ id }) => id));
    const gone = this.store.getPivots(sheet).filter(({ id }) => !kept.has(id));

    return [
      ...gone.map(({ id }): DocumentOp => ({ op: "removePivot", sheet, id })),
      ...pivots.map((pivot): DocumentOp => ({ op: "setPivot", sheet, pivot })),
    ];
  }
}
