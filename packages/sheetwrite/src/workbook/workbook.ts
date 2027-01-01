import type { Edit } from "#workbook/edit";
import { Engine, type GridReader, type NumbersToShorten } from "#workbook/engine";
import type { Sheet } from "#workbook/sheet";
import type { EditOptions, EditResult, Problem } from "#workbook/types";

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

/** Told when the engine had stopped. `null` in place of a date: it can't be opened again. */
export interface Reopened {
  readonly writtenAt: Date | null;
  /** The changes since then that are gone. */
  readonly missingCount: number;
}

/** Told after each change, and with its argument after a stop. A listener must not throw. */
export type ChangeListener = (reopened?: Reopened) => void;

/** The texts of one grid's numbers, kept from a frame to the next. A new engine makes its own. */
export interface WorkbookReader {
  made: { readonly by: Engine; readonly reader: GridReader } | null;
}

/** An engine that stops twice without one picture in between would stop again and again. */
const SWAPS_WITHOUT_PICTURE_MAX = 2;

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
  #changeCount = 0;
  #swapsWithoutPicture = 0;
  readonly #listeners = new Set<ChangeListener>();
  #lastTurn: Promise<unknown> = Promise.resolve();
  #isClosed = false;
  #moment: Moment;
  /** For each edit that can be undone or redone, whether it moves cells. */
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
    return this.#inTurn(() => {
      const result = this.#make((engine) => engine.undo());
      return this.#step(result, this.#undoable, this.#redoable);
    });
  }

  redo(): Promise<EditResult> {
    return this.#inTurn(() => {
      const result = this.#make((engine) => engine.redo());
      return this.#step(result, this.#redoable, this.#undoable);
    });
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

  /** The edges of the filled block around a cell: first row and column, last row and column. */
  currentRegion(sheetId: string, row: number, column: number): ArrayLike<number> {
    return this.#ask((engine) => engine.currentRegion(sheetId, row, column)) ?? [];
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
    const packed = this.#ask((engine) => {
      if (own.made?.by !== engine) own.made = { by: engine, reader: engine.openReader() };
      return engine.view(own.made.reader, sheetId, parts);
    });
    if (packed) this.#swapsWithoutPicture = 0;
    return packed;
  }

  /** For General numbers that are wider than their cells. `null` while the engine has stopped. */
  shortenNumbers(asked: NumbersToShorten): string[] | null {
    return this.#ask((engine) => engine.shortenNumbers(asked));
  }

  async close(): Promise<void> {
    await this.#inTurn(() => {
      this.#isClosed = true;
      this.#engine.close();
    });
  }

  #inTurn<Answer>(call: () => Answer): Promise<Answer> {
    const turn = this.#lastTurn.then(() => {
      const mustSwap = this.#engine.hasStopped && !this.#isClosed && this.#canSwap;
      return mustSwap ? this.#swapEngine(this.#beginning).then(call) : call();
    });
    this.#lastTurn = turn.catch(() => undefined);
    return turn;
  }

  get #canSwap(): boolean {
    return this.#swapsWithoutPicture < SWAPS_WITHOUT_PICTURE_MAX;
  }

  /**
   * The one place for questions. Without an engine the answer is `null`, and the next turn opens a
   * new one. Whoever asked keeps what he has.
   */
  #ask<Answer>(question: (engine: Engine) => Answer): Answer | null {
    if (this.#isClosed || this.#engine.hasStopped) return null;

    try {
      return question(this.#engine);
    } catch (error) {
      this.#noteStop(error);
      return null;
    }
  }

  /** The one place for changes. The one in which the engine stops isn't made, and never again. */
  #make(change: (engine: Engine) => EditResult): EditResult {
    try {
      return change(this.#engine);
    } catch (error) {
      this.#noteStop(error);
      const { version } = this.#moment;
      return { status: "refused", version, writtenCells: [], movedCells: [], problems: [NOT_MADE] };
    }
  }

  /** Any other error is a wrong call, and goes on to its caller. */
  #noteStop(error: unknown): void {
    if (!this.#engine.hasStopped) throw error;

    reportError(error);
    void this.#inTurn(() => undefined);
  }

  /**
   * Opens the workbook again in a new engine. All calls wait for it. Cells that were chosen before
   * count as moved, because what stood in them may be gone.
   */
  async #swapEngine({ open, sheets, writtenAt }: Beginning): Promise<void> {
    const stopped = this.#engine;
    this.#engine = await open();
    stopped.close();

    this.#swapsWithoutPicture += 1;
    this.#sheets = sheets;
    this.#merges.clear();
    this.#undoable = [];
    this.#redoable = [];
    this.#moment = { version: this.#engine.version, moveCount: this.#moment.moveCount + 1 };
    const missingCount = this.#changeCount;
    this.#changeCount = 0;
    this.#tell({ writtenAt: this.#canSwap ? writtenAt : null, missingCount });
  }

  #announce({ status, version }: EditResult, movesCells: boolean): void {
    if (status !== "changed") return;

    this.#changeCount += 1;
    this.#moment = { version, moveCount: this.#moment.moveCount + Number(movesCells) };
    this.#sheets = this.#sheets.map((sheet) => this.#engine.withSize(sheet));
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
