import { packCellBlock } from "@sheetwrite/wasm";

import { cellName, areasName } from "#grid/address";
import { Grid } from "#grid/grid";
import { KIND_NUMBER, KIND_TEXT, ShownCells } from "#grid/paint/shown-cells";
import type { PaintedStyle } from "#grid/paint/theme";
import { type GridState, typingIn } from "#grid/state";
import type { Edit } from "#workbook/edit";
import { Engine } from "#workbook/engine";
import type { EditResult } from "#workbook/types";
import {
  type Beginning,
  type ChangeListener,
  type PlannedEdit,
  Workbook,
  type WorkbookReader,
} from "#workbook/workbook";

const address = new URLSearchParams(location.search);
const ROW_COUNT = Number(address.get("rows") ?? 2_000);
const SHEET = { id: "data", name: "Data", rowCount: ROW_COUNT, columnCount: 100 };
const FILLED_COLUMNS = 20;
const LOCKED_CELL = "B3";

/** What the grids have cost since somebody set it to zero. */
interface Counts {
  views: number;
  bytes: number;
  texts: number;
  measuredTexts: number;
}

const NOTHING: Counts = { views: 0, bytes: 0, texts: 0, measuredTexts: 0 };

class StoryWorkbook extends Workbook {
  counts = { ...NOTHING };
  /** How many grids hold on to this workbook. */
  readers = 0;
  listeners = 0;
  /** How many engines it has had. */
  engineCount = 1;
  #newest: Engine;
  #mayOpen = Promise.withResolvers<void>();
  #answers = Promise.withResolvers<void>();

  constructor(engine: Engine, beginning: Beginning) {
    super(engine, {
      ...beginning,
      open: async () => {
        await this.#mayOpen.promise;
        this.#newest = await beginning.open();
        this.engineCount += 1;
        return this.#newest;
      },
    });
    this.#newest = engine;
    this.#mayOpen.resolve();
  }

  /** Until an edit can do it. One sees it after the next change. */
  merge(area: string): void {
    const change = { type: "merge", sheetId: SHEET.id, put: { id: `merge-${area}`, area } };
    const answer = this.#newest.store.changeObjects(JSON.stringify([change]), false);
    if (JSON.parse(answer).refused) throw new Error(answer);
  }

  /** The next call reads far beyond the engine's memory, which is a real fault in WebAssembly. */
  stopEngine(): void {
    Reflect.set(this.#newest.store, "__wbg_ptr", 0xffff_fff0);
  }

  /** From now on, no new engine is ready before `releaseEngine`. */
  holdEngine(): void {
    this.#mayOpen = Promise.withResolvers<void>();
  }

  releaseEngine(): void {
    this.#mayOpen.resolve();
  }

  /** From now on, real answers reach whoever waits only after `releaseAnswers`. */
  holdAnswers(): void {
    this.#answers = Promise.withResolvers<void>();
  }

  releaseAnswers(): void {
    this.#answers.resolve();
  }

  override async editInTurn(plan: () => PlannedEdit): Promise<EditResult> {
    const { promise } = this.#answers;
    const result = await super.editInTurn(plan);
    await promise;
    return result;
  }

  override openReader(): WorkbookReader {
    const reader = super.openReader();
    this.readers += 1;
    return reader;
  }

  override closeReader(reader: WorkbookReader): void {
    this.readers -= 1;
    super.closeReader(reader);
  }

  override subscribe(listener: ChangeListener): () => void {
    const stop = super.subscribe(listener);
    this.listeners += 1;
    return () => {
      this.listeners -= 1;
      stop();
    };
  }

  override view(reader: WorkbookReader, sheetId: string, parts: Uint32Array): Uint8Array | null {
    const packed = super.view(reader, sheetId, parts);
    this.counts.views += 1;
    this.counts.bytes += packed?.byteLength ?? 0;
    return packed;
  }
}

async function openFilledEngine(): Promise<Engine> {
  const engine = await Engine.start();
  engine.addSheet(SHEET);

  const cells = Array.from({ length: ROW_COUNT * FILLED_COLUMNS }, (_, index) => ({
    row: index % ROW_COUNT,
    column: Math.floor(index / ROW_COUNT),
  }));
  const isText = (column: number): boolean => column % 4 === 2;
  const block = packCellBlock({
    rows: ROW_COUNT,
    cols: FILLED_COLUMNS,
    kinds: Uint8Array.from(cells, ({ column }) => (isText(column) ? KIND_TEXT : KIND_NUMBER)),
    numbers: Float64Array.from(cells, ({ row, column }) => (row + 1) * 100 + column),
    texts: cells.map(({ row, column }) => (isText(column) ? `Order ${row + 1}` : undefined)),
  });
  const fill: Edit = {
    action: "writeCells",
    target: `${SHEET.name}!A1:T${ROW_COUNT}`,
    values: { block: 0 },
  };
  const { status, problems } = engine.edit([fill], {}, [block]);
  if (status !== "changed") throw new Error(problems.map(({ message }) => message).join(" "));

  const lock = {
    type: "protectedRange",
    sheetId: SHEET.id,
    put: { id: "lock", areas: [LOCKED_CELL] },
  };
  const answer = engine.store.changeObjects(JSON.stringify([lock]), false);
  if (JSON.parse(answer).refused) throw new Error(answer);

  return engine;
}

async function openFilledWorkbook(): Promise<StoryWorkbook> {
  const beginning = { sheets: [SHEET], writtenAt: new Date(), open: openFilledEngine };
  const workbook = new StoryWorkbook(await openFilledEngine(), beginning);
  workbook.releaseAnswers();
  return workbook;
}

/** Counts on every canvas of the page. */
function countTexts(counts: () => Counts): void {
  const { fillText, measureText } = CanvasRenderingContext2D.prototype;
  CanvasRenderingContext2D.prototype.fillText = function (...call) {
    counts().texts += 1;
    fillText.apply(this, call);
  };
  CanvasRenderingContext2D.prototype.measureText = function (text) {
    counts().measuredTexts += 1;
    return measureText.call(this, text);
  };
}

/** What the tests and a person at the console may use. */
export interface FirstLook {
  readonly workbook: StoryWorkbook;
  readonly first: Grid;
  readonly second: Grid;
  /** Another workbook, which no grid shows yet. */
  readonly other: StoryWorkbook;
  readonly state: GridState;
  /** The selected cells of the first grid, and the active one. */
  readonly selected: readonly [string, string];
  countFromZero(): void;
  textAt(row: number, column: number): string;
  lookAt(row: number, column: number): PaintedStyle;
  nextFrame(): Promise<void>;
}

declare global {
  var firstLook: FirstLook | undefined;
}

function shownAt(workbook: Workbook, row: number, column: number): ShownCells | undefined {
  const reader = workbook.openReader();
  const packed = workbook.view(reader, SHEET.id, Uint32Array.of(1, 1, row, column));
  workbook.closeReader(reader);
  return packed ? ShownCells.read(packed)[0] : undefined;
}

/** After this, whatever was ordered before has been drawn. */
function nextFrame(): Promise<void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  return promise;
}

function hostOf(id: string): HTMLElement {
  const host = document.getElementById(id);
  if (!host) throw new Error(`The page has no ${id}.`);
  return host;
}

async function start(): Promise<FirstLook> {
  const frozen = address.has("frozen") ? { rows: 2, columns: 1 } : { rows: 0, columns: 0 };
  const [workbook, other] = await Promise.all([openFilledWorkbook(), openFilledWorkbook()]);
  const first = new Grid(hostOf("first"), workbook, frozen);
  const second = new Grid(hostOf("second"), workbook, frozen);
  countTexts(() => workbook.counts);
  return {
    workbook,
    other,
    first,
    second,
    get state() {
      return first.state;
    },
    get selected() {
      const { selection } = typingIn(first.state);
      return [areasName(selection.areas), cellName(selection.activeCell)] as const;
    },
    countFromZero: () => {
      workbook.counts = { ...NOTHING };
    },
    textAt: (row, column) => shownAt(workbook, row, column)?.textAt(0) ?? "",
    lookAt: (row, column) => JSON.parse(shownAt(workbook, row, column)?.lookAt(0) ?? "{}"),
    nextFrame,
  };
}

const status = hostOf("status");
try {
  globalThis.firstLook = await start();
  status.textContent = `${LOCKED_CELL} is locked. A3 holds ${globalThis.firstLook.textAt(2, 0)}.`;
} catch (error) {
  status.textContent = `The story can't begin: ${String(error)}`;
  throw error;
}
