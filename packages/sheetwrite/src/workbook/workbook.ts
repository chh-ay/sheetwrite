import type { Edit } from "#workbook/edit";
import { Engine, type GridReader, type NumbersToShorten } from "#workbook/engine";
import type { Sheet } from "#workbook/sheet";
import type { EditOptions, EditResult } from "#workbook/types";

/** What stood in a cell may stand in another one afterwards. */
const MOVES_CELLS: Readonly<Record<Edit["action"], boolean>> = {
  enterText: false,
  writeCells: false,
  clearCells: false,
  setCellStyle: false,
  insertCells: true,
  sortRows: true,
};

/** As many as Rust keeps. */
const UNDO_STEPS_MAX = 200;

/** When somebody chose cells. Whoever keeps a cell for later keeps this with it. */
export interface Moment {
  /** Only says whether the workbook is still the same; a version has no order. */
  readonly version: string;
  /** How many changes had moved cells until then. */
  readonly moveCount: number;
}

export interface PlannedEdit {
  readonly edits: readonly Edit[];
  readonly options: EditOptions;
  readonly blocks: Uint8Array[];
}

/** Cells that somebody chose in a picture, for an edit that comes later. */
export interface ChosenCells {
  readonly chosenAt: Moment;
  areSame(): boolean;
}

export async function openWorkbook(content: {
  readonly sheets: readonly Omit<Sheet, "id">[];
}): Promise<Workbook> {
  const engine = await Engine.start();
  const sheets = content.sheets.map((sheet, index) => ({ ...sheet, id: `sheet-${index + 1}` }));
  for (const sheet of sheets) engine.addSheet(sheet);
  return new Workbook(engine, sheets);
}

export class Workbook {
  readonly #engine: Engine;
  readonly #listeners = new Set<() => void>();
  #lastTurn: Promise<unknown> = Promise.resolve();
  #isClosed = false;
  #moment: Moment;
  /** For each edit that can be undone or redone, whether it moves cells. */
  #undoable: boolean[] = [];
  #redoable: boolean[] = [];
  readonly #merges = new Map<string, { version: string; areas: readonly string[] }>();
  #sheets: readonly Sheet[];

  constructor(engine: Engine, sheets: readonly Sheet[]) {
    this.#engine = engine;
    this.#sheets = sheets;
    this.#moment = { version: engine.version, moveCount: 0 };
  }

  get sheets(): readonly Sheet[] {
    return this.#sheets;
  }

  sheetWithId(sheetId: string): Sheet {
    const sheet = this.sheets.find(({ id }) => id === sheetId);
    if (!sheet) throw new Error(`There is no sheet ${sheetId}.`);
    return sheet;
  }

  get moment(): Moment {
    return this.#moment;
  }

  /** Until Rust gives back moved places, this tells whether cells can have moved at all. */
  keepsPlacesSince({ moveCount }: Moment): boolean {
    return moveCount === this.#moment.moveCount;
  }

  /** `blocks` are what `packCellBlock` made, for edits that name one. */
  edit(
    edits: readonly Edit[],
    options: EditOptions = {},
    blocks: Uint8Array[] = [],
  ): Promise<EditResult> {
    return this.editInTurn(() => ({ edits, options, blocks }));
  }

  /**
   * Edits of cells that somebody chose earlier. The engine refuses them if they aren't the same any
   * more. `edits` is called when their turn has come.
   */
  editChosen(
    chosen: ChosenCells,
    edits: () => readonly Edit[],
    options: EditOptions = {},
    blocks: Uint8Array[] = [],
  ): Promise<EditResult> {
    return this.editInTurn(() => ({
      edits: edits(),
      options: chosen.areSame()
        ? options
        : { ...options, expectedVersion: chosen.chosenAt.version },
      blocks,
    }));
  }

  /** Asks for the edit only when its turn comes, because the workbook may have changed until then. */
  protected editInTurn(plan: () => PlannedEdit): Promise<EditResult> {
    return this.#inTurn(() => {
      const { edits, options, blocks } = plan();
      const result = this.#engine.edit(edits, options, blocks);
      const movesCells = edits.some(({ action }) => MOVES_CELLS[action]);
      if (result.status === "changed") {
        // With one of these, Rust makes no undo step for it. What isn't listed counts as a move.
        const hasOwnStep = options.completes === undefined && options.permissions === undefined;
        if (hasOwnStep) this.#undoable.push(movesCells);
        else this.#undoable = [];
        if (this.#undoable.length > UNDO_STEPS_MAX) this.#undoable.shift();
        this.#redoable = [];
      }
      this.#announce(result, movesCells);
      return result;
    });
  }

  undo(): Promise<EditResult> {
    return this.#inTurn(() => this.#step(this.#engine.undo(), this.#undoable, this.#redoable));
  }

  redo(): Promise<EditResult> {
    return this.#inTurn(() => this.#step(this.#engine.redo(), this.#redoable, this.#undoable));
  }

  #step(result: EditResult, from: boolean[], to: boolean[]): EditResult {
    if (result.status === "changed") {
      // An edit from before this workbook was opened may have moved cells.
      const movesCells = from.pop() ?? true;
      to.push(movesCells);
      this.#announce(result, movesCells);
    }
    return result;
  }

  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** The addresses of a sheet's merged cells, such as `C3:D5`. Another list when they changed. */
  mergesOf(sheetId: string): readonly string[] {
    const known = this.#merges.get(sheetId);
    const { version } = this.#moment;
    if (known?.version === version) return known.areas;

    let areas = known?.areas ?? [];
    try {
      areas = this.#engine.mergesOf(sheetId);
    } catch (error) {
      // Without the engine, one still selects in the last picture, with the last list.
      if (!this.#isClosed) reportError(error);
    }
    this.#merges.set(sheetId, { version, areas });
    return areas;
  }

  /** The edges of the filled block around a cell: first row and column, last row and column. */
  currentRegion(sheetId: string, row: number, column: number): ArrayLike<number> {
    try {
      return this.#engine.currentRegion(sheetId, row, column);
    } catch (error) {
      // Without the engine, one still selects, as with the merged cells above.
      if (!this.#isClosed) reportError(error);
      return [];
    }
  }

  openReader(): GridReader {
    return this.#engine.openReader();
  }

  /** The reader of a closed workbook has gone with its engine. */
  closeReader(reader: GridReader): void {
    if (this.#isClosed) return;
    // The engine can have stopped while it used the reader, and the grid still has to let go of it.
    try {
      reader.free();
    } catch (error) {
      reportError(error);
    }
  }

  /** What is in sight, at once, also where a value isn't there yet. */
  view(reader: GridReader, sheetId: string, parts: Uint32Array): Uint8Array {
    return this.#engine.view(reader, sheetId, parts);
  }

  /** For General numbers that are wider than their cells. */
  shortenNumbers(asked: NumbersToShorten): string[] {
    return this.#engine.shortenNumbers(asked);
  }

  async close(): Promise<void> {
    await this.#inTurn(() => {
      this.#isClosed = true;
      this.#engine.close();
    });
  }

  #inTurn<Answer>(call: () => Answer): Promise<Answer> {
    const turn = this.#lastTurn.then(call);
    this.#lastTurn = turn.catch(() => undefined);
    return turn;
  }

  #announce({ status, version }: EditResult, movesCells: boolean): void {
    if (status !== "changed") return;

    this.#moment = { version, moveCount: this.#moment.moveCount + Number(movesCells) };
    this.#sheets = this.#sheets.map((sheet) => this.#engine.withSize(sheet));
    for (const listener of this.#listeners) {
      // The edit is made, so a listener that throws must not look like a refusal to its caller.
      try {
        listener();
      } catch (error) {
        reportError(error);
      }
    }
  }
}
