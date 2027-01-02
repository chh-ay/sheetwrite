import type { Edit } from "#workbook/edit";
import {
  type CellPlace,
  type Direction,
  Engine,
  type GridReader,
  type NumbersToShorten,
} from "#workbook/engine";
import type { Sheet } from "#workbook/sheet";
import type { EditOptions, EditResult, Problem } from "#workbook/types";

/** What stood in a cell may stand in another one afterwards. */
const MOVES_CELLS: Readonly<Record<Edit["action"], boolean>> = {
  enterText: false,
  writeCells: false,
  clearCells: false,
  setCellStyle: false,
  insertCells: true,
  deleteCells: true,
  sortRows: true,
};

/** As many as Rust keeps. */
const UNDO_STEPS_MAX = 200;

const NOT_MADE: Problem = {
  code: "internal-fault",
  severity: "error",
  count: 1,
  message: "The change was not made.",
  hint: "",
};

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

/** What a workbook is opened from, and opened from again when its engine has stopped. */
export interface Beginning {
  readonly sheets: readonly Sheet[];
  readonly writtenAt: Date;
  /** Each time a new engine. */
  open(): Promise<Engine>;
}

/** Told when the engine had stopped. `null` in place of a date: it isn't opened again. */
export interface Reopened {
  readonly writtenAt: Date | null;
  /** All changes since then that are gone, also those from before an earlier stop. */
  readonly missingCount: number;
}

/** Told after each change, and with its argument after a stop. A listener must not throw. */
export type ChangeListener = (reopened?: Reopened) => void;

/** The texts of one grid's numbers, kept from a frame to the next. A new engine makes its own. */
export interface WorkbookReader {
  made: { readonly by: Engine; readonly reader: GridReader } | null;
}

/** An engine that stops in a call from before this has failed to start, whatever it still answered. */
const START_MS = 1_000;
const FAILED_STARTS_MAX = 3;

export async function openWorkbook(content: {
  readonly sheets: readonly Omit<Sheet, "id">[];
}): Promise<Workbook> {
  const sheets = content.sheets.map((sheet, index) => ({ ...sheet, id: `sheet-${index + 1}` }));
  const open = async (): Promise<Engine> => {
    const engine = await Engine.start();
    for (const sheet of sheets) engine.addSheet(sheet);
    return engine;
  };
  return new Workbook(await open(), { sheets, writtenAt: new Date(), open });
}

export class Workbook {
  #engine: Engine;
  readonly #beginning: Beginning;
  /** What would be missing if the engine stopped now. */
  #changeCount = 0;
  #openedAt = performance.now();
  #failedStarts = 0;
  #hasGivenUp = false;
  readonly #listeners = new Set<ChangeListener>();
  #lastTurn: Promise<unknown> = Promise.resolve();
  #isClosed = false;
  #moment: Moment;
  /** For each edit that can be undone or redone, whether that may move cells. */
  #undoable: boolean[] = [];
  #redoable: boolean[] = [];
  readonly #merges = new Map<string, { version: string; areas: readonly string[] }>();
  #sheets: readonly Sheet[];

  constructor(engine: Engine, beginning: Beginning) {
    this.#engine = engine;
    this.#beginning = beginning;
    this.#sheets = beginning.sheets;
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
      const result = this.#make((engine) => engine.edit(edits, options, blocks));
      const movesCells = edits.some(({ action }) => MOVES_CELLS[action]);
      if (result.status === "changed") {
        // With one of these, Rust makes no undo step for it, or joins it to an earlier one.
        const hasOwnStep = options.completes === undefined && options.permissions === undefined;
        if (hasOwnStep) {
          this.#undoable.push(movesCells);
          if (this.#undoable.length > UNDO_STEPS_MAX) this.#undoable.shift();
          this.#redoable = [];
        } else {
          this.#undoable.fill(true);
          this.#redoable.fill(true);
        }
      }
      this.#announce(result, movesCells, 1);
      return result;
    });
  }

  undo(): Promise<EditResult> {
    return this.#inTurn(() =>
      this.#step((engine) => engine.undo(), this.#undoable, this.#redoable, -1),
    );
  }

  redo(): Promise<EditResult> {
    return this.#inTurn(() =>
      this.#step((engine) => engine.redo(), this.#redoable, this.#undoable, 1),
    );
  }

  /** What was done while the workbook was being filled is no step of the person's. */
  #step(
    take: (engine: Engine) => EditResult,
    from: boolean[],
    to: boolean[],
    countBy: 1 | -1,
  ): EditResult {
    const movesCells = from.at(-1);
    if (movesCells === undefined) return this.#notMade("unchanged");

    const result = this.#make(take);
    if (result.status === "changed") {
      from.pop();
      to.push(movesCells);
      // An undo with a problem has left something of the change in the workbook.
      const isWhole = countBy === 1 || result.problems.length === 0;
      this.#announce(result, movesCells, isWhole ? countBy : 0);
    }
    // Rust may have dropped the step, and then the next one stands in its place.
    else from.fill(true);
    return result;
  }

  subscribe(listener: ChangeListener): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  /** The addresses of a sheet's merged cells, such as `C3:D5`. Another list when they changed. */
  mergesOf(sheetId: string): readonly string[] {
    const known = this.#merges.get(sheetId);
    const { version } = this.#moment;
    if (known?.version === version) return known.areas;

    const areas = this.#ask((engine) => engine.mergesOf(sheetId));
    // Without the engine, one still selects in the last picture, with the last list.
    if (!areas) return known?.areas ?? [];

    this.#merges.set(sheetId, { version, areas });
    return areas;
  }

  /**
   * What the cell editor opens with, in its turn, so that every edit before it is in the text.
   * `null` when there is no engine or the cell isn't loaded.
   */
  inputText(sheetId: string, cell: CellPlace): Promise<string | null> {
    return this.#inTurn(() => this.#ask((engine) => engine.inputText(sheetId, cell)) ?? null);
  }

  /**
   * The edges of the filled block around a cell: first row and column, last row and column. Empty
   * for an empty cell, and `null` while the engine has stopped.
   */
  currentRegion(sheetId: string, row: number, column: number): ArrayLike<number> | null {
    return this.#ask((engine) => engine.currentRegion(sheetId, row, column));
  }

  /** In the last filled row and the last filled column. `null` while the engine has stopped. */
  lastFilledCell(sheetId: string): CellPlace | null {
    return this.#ask((engine) => engine.lastFilledCell(sheetId));
  }

  /** The row, or the column, where the data ends or goes on. `null` while the engine has stopped. */
  dataEdge(sheetId: string, from: CellPlace, direction: Direction): number | null {
    return this.#ask((engine) => engine.dataEdge(sheetId, from, direction));
  }

  openReader(): WorkbookReader {
    if (this.#isClosed) throw new Error("The workbook is closed.");
    return { made: null };
  }

  /** What a closed or stopped engine has made has gone with it. */
  closeReader({ made }: WorkbookReader): void {
    if (made && !this.#isClosed && !made.by.hasStopped) made.reader.free();
  }

  /** What is in sight, at once. `null` while the engine has stopped. */
  view(own: WorkbookReader, sheetId: string, parts: Uint32Array): Uint8Array | null {
    return this.#ask((engine) => {
      if (own.made?.by !== engine) own.made = { by: engine, reader: engine.openReader() };
      return engine.view(own.made.reader, sheetId, parts);
    });
  }

  /** For General numbers that are wider than their cells. `null` while the engine has stopped. */
  shortenNumbers(asked: NumbersToShorten): string[] | null {
    return this.#ask((engine) => engine.shortenNumbers(asked));
  }

  /** It can't be opened again after stop upon stop. */
  get hasGivenUp(): boolean {
    return this.#hasGivenUp;
  }

  /** In its turn, too, but it needs no new engine in place of a stopped one. */
  async close(): Promise<void> {
    this.#lastTurn = this.#lastTurn.then(() => {
      if (this.#isClosed) return;

      this.#isClosed = true;
      try {
        this.#engine.close();
      } catch (error) {
        reportError(error);
      }
    });
    await this.#lastTurn;
  }

  #inTurn<Answer>(call: () => Answer): Promise<Answer> {
    const turn = this.#lastTurn.then(() => {
      const isReady = !this.#engine.hasStopped || this.#isClosed || this.#hasGivenUp;
      return isReady ? call() : this.#reopen().then(call);
    });
    this.#lastTurn = turn.catch(() => undefined);
    return turn;
  }

  /** An opening that fails is a failed start, too. */
  async #reopen(): Promise<void> {
    // First of all, because the new one may need its memory.
    this.#engine.close();
    while (this.#engine.hasStopped && this.#failedStarts <= FAILED_STARTS_MAX) {
      try {
        await this.#swapEngine(this.#beginning);
      } catch (error) {
        this.#failedStarts += 1;
        reportError(error);
      }
    }
    if (!this.#engine.hasStopped) return;

    this.#hasGivenUp = true;
    this.#tell({ writtenAt: null, missingCount: this.#changeCount });
  }

  /**
   * The one place for questions. Without an engine the answer is `null`, and the next turn opens a
   * new one. Whoever asked keeps what he has.
   */
  #ask<Answer>(question: (engine: Engine) => Answer): Answer | null {
    if (this.#isClosed || this.#engine.hasStopped) return null;

    const calledAt = performance.now();
    try {
      return question(this.#engine);
    } catch (error) {
      this.#noteStop(error, calledAt);
      return null;
    }
  }

  /** The one place for changes. The one in which the engine stops isn't made, and never again. */
  #make(change: (engine: Engine) => EditResult): EditResult {
    // It can also have stopped a moment ago, while this change was being planned.
    if (this.#isClosed || this.#engine.hasStopped) return this.#notMade("refused", [NOT_MADE]);

    const calledAt = performance.now();
    try {
      return change(this.#engine);
    } catch (error) {
      this.#noteStop(error, calledAt);
      return this.#notMade("refused", [NOT_MADE]);
    }
  }

  #notMade(status: "refused" | "unchanged", problems: readonly Problem[] = []): EditResult {
    const { version } = this.#moment;
    return { status, version, writtenCells: [], movedCells: [], problems };
  }

  /** Any other error is a wrong call, and goes on to its caller. */
  #noteStop(error: unknown, calledAt: number): void {
    if (!this.#engine.hasStopped) throw error;

    const hadStarted = calledAt - this.#openedAt > START_MS;
    this.#failedStarts = hadStarted ? 0 : this.#failedStarts + 1;
    reportError(error);
    void this.#inTurn(() => undefined);
  }

  /**
   * Opens the workbook again in a new engine. All calls wait for it. Cells that were chosen before
   * count as moved, because what stood in them may be gone.
   */
  async #swapEngine({ open, sheets, writtenAt }: Beginning): Promise<void> {
    this.#engine = await open();
    this.#openedAt = performance.now();
    this.#sheets = sheets;
    this.#merges.clear();
    this.#undoable = [];
    this.#redoable = [];
    this.#moment = { version: this.#engine.version, moveCount: this.#moment.moveCount + 1 };
    this.#tell({ writtenAt, missingCount: this.#changeCount });
  }

  #announce({ status, version }: EditResult, movesCells: boolean, countBy: number): void {
    if (status !== "changed") return;

    this.#changeCount += countBy;
    this.#moment = { version, moveCount: this.#moment.moveCount + Number(movesCells) };
    this.#sheets = this.#sheets.map(
      (sheet) => this.#ask((engine) => engine.withSize(sheet)) ?? sheet,
    );
    this.#tell();
  }

  #tell(reopened?: Reopened): void {
    for (const listener of this.#listeners) {
      // What is told has happened, so a listener that throws must not look like a refusal of it.
      try {
        listener(reopened);
      } catch (error) {
        reportError(error);
      }
    }
  }
}
