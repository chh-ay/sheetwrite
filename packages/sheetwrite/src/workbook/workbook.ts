import type { Edit } from "#workbook/edit";
import { Engine, type GridReader } from "#workbook/engine";
import type { EditOptions, EditResult } from "#workbook/types";

export interface Sheet {
  readonly id: string;
  readonly name: string;
}

/** `open` will read the size from the file. */
const ROW_COUNT = 2_000;
const COLUMN_COUNT = 100;

/** What stood in a cell may stand in another one afterwards. */
const MOVES_CELLS: Readonly<Record<Edit["action"], boolean>> = {
  enterText: false,
  writeCells: false,
  clearCells: false,
  insertCells: true,
  sortRows: true,
};

export interface PlannedEdit {
  readonly edits: readonly Edit[];
  readonly options: EditOptions;
  readonly blocks: Uint8Array[];
}

export async function openWorkbook(content: {
  readonly sheets: readonly { readonly name: string }[];
}): Promise<Workbook> {
  const engine = await Engine.start();
  const sheets = content.sheets.map(({ name }, index) => ({ id: `sheet-${index + 1}`, name }));
  for (const { id, name } of sheets) engine.addSheet(id, name, ROW_COUNT, COLUMN_COUNT);
  return new Workbook(engine, sheets);
}

export class Workbook {
  readonly rowCount = ROW_COUNT;
  readonly columnCount = COLUMN_COUNT;
  readonly #engine: Engine;
  readonly #listeners = new Set<() => void>();
  #lastTurn: Promise<unknown> = Promise.resolve();
  #revision: number;
  #lastMoveRevision: number;

  constructor(
    engine: Engine,
    readonly sheets: readonly Sheet[],
  ) {
    this.#engine = engine;
    this.#revision = engine.revision;
    this.#lastMoveRevision = this.#revision;
  }

  /** Counts the changes. Whoever keeps a cell for later keeps this number with it. */
  get revision(): number {
    return this.#revision;
  }

  /** Until Rust gives back moved places, this tells whether cells can have moved at all. */
  keepsPlacesSince(revision: number): boolean {
    return revision >= this.#lastMoveRevision;
  }

  /** `blocks` are what `packCellBlock` made, for edits that name one. */
  edit(
    edits: readonly Edit[],
    options: EditOptions = {},
    blocks: Uint8Array[] = [],
  ): Promise<EditResult> {
    return this.editInTurn(() => ({ edits, options, blocks }));
  }

  /** An edit of cells that were chosen at `revision`. The engine refuses it if they have moved since. */
  editPlaces(
    revision: number,
    edit: Edit,
    options: EditOptions = {},
    blocks: Uint8Array[] = [],
  ): Promise<EditResult> {
    return this.editInTurn(() => ({
      edits: [edit],
      options: this.keepsPlacesSince(revision)
        ? options
        : { ...options, expectedLocalRevision: revision },
      blocks,
    }));
  }

  /** Asks for the edit only when its turn comes, because the workbook may have changed until then. */
  protected editInTurn(plan: () => PlannedEdit): Promise<EditResult> {
    return this.#inTurn(() => {
      const { edits, options, blocks } = plan();
      const result = this.#engine.edit(edits, options, blocks);
      this.#announce(
        result,
        edits.some(({ action }) => MOVES_CELLS[action]),
      );
      return result;
    });
  }

  undo(): Promise<EditResult> {
    return this.#inTurn(() => {
      const result = this.#engine.undo();
      this.#announce(result, true);
      return result;
    });
  }

  subscribe(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  openReader(): GridReader {
    return this.#engine.openReader();
  }

  /** What is in sight, at once, also where a value isn't there yet. */
  view(reader: GridReader, sheetId: string, parts: Uint32Array): Uint8Array {
    return this.#engine.view(reader, sheetId, parts);
  }

  async close(): Promise<void> {
    await this.#inTurn(() => this.#engine.close());
  }

  #inTurn<Answer>(call: () => Answer): Promise<Answer> {
    const turn = this.#lastTurn.then(call);
    this.#lastTurn = turn.catch(() => undefined);
    return turn;
  }

  #announce({ status, localRevision }: EditResult, movesCells: boolean): void {
    if (status !== "changed") return;

    this.#revision = localRevision;
    if (movesCells) this.#lastMoveRevision = localRevision;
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
