import { packCellBlock } from "@sheetwrite/wasm";

import { cellName, areasName } from "#grid/address";
import { Grid } from "#grid/grid";
import { KIND_NUMBER, KIND_TEXT, ShownCells } from "#grid/paint/shown-cells";
import type { PaintedStyle } from "#grid/paint/theme";
import { type GridState, typingIn } from "#grid/state";
import type { Edit } from "#workbook/edit";
import { Engine, type GridReader } from "#workbook/engine";
import type { Sheet } from "#workbook/sheet";
import type { EditResult } from "#workbook/types";
import { type PlannedEdit, Workbook } from "#workbook/workbook";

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
  readonly #stop: () => void;
  readonly #merge: (area: string) => void;
  #answers = Promise.withResolvers<void>();

  constructor(engine: Engine, sheets: readonly Sheet[]) {
    super(engine, sheets);
    this.#stop = () => engine.store.free();
    this.#merge = (area) => {
      const put = { id: `merge-${area}`, area };
      const change = { type: "merge", sheetId: SHEET.id, put };
      const answer = engine.store.changeObjects(JSON.stringify([change]), false);
      if (JSON.parse(answer).refused) throw new Error(answer);
    };
  }

  /** Until an edit can do it. One sees it after the next change. */
  merge(area: string): void {
    this.#merge(area);
  }

  /** As after a fault in Rust: every call throws from now on. */
  stopEngine(): void {
    this.#stop();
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

  override openReader(): GridReader {
    const reader = super.openReader();
    this.readers += 1;
    return reader;
  }

  override closeReader(reader: GridReader): void {
    this.readers -= 1;
    super.closeReader(reader);
  }

  override subscribe(listener: () => void): () => void {
    const stop = super.subscribe(listener);
    this.listeners += 1;
    return () => {
      this.listeners -= 1;
      stop();
    };
  }

  override view(reader: GridReader, sheetId: string, parts: Uint32Array): Uint8Array {
    const packed = super.view(reader, sheetId, parts);
    this.counts.views += 1;
    this.counts.bytes += packed.byteLength;
    return packed;
  }
}

async function openFilledWorkbook(): Promise<StoryWorkbook> {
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

  const workbook = new StoryWorkbook(engine, [SHEET]);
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
  const [cells] = ShownCells.read(
    workbook.view(reader, SHEET.id, Uint32Array.of(1, 1, row, column)),
  );
  reader.free();
  return cells;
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
