import { cellsReadToApply } from "../operation-facts.js";
import type { DataSourcePage } from "../types/data.js";
import type { DocumentOp, WorkbookSnapshot } from "../types/document.js";
import type { Transaction } from "../types/transaction.js";
import type { SheetHandles } from "./sheet-registry.js";
import type { KnownCells } from "./unloaded-cells.js";

/** The document is copied anew when the changes since weigh more than this. */
const WEIGHT_MAX = 200_000;

/** Of one operation, beside a weight of 1 for each cell that it holds. */
const OPERATION_WEIGHT = 10;

/** What the engine was told when `after` changes were made. */
interface StepBetween<Engine> {
  after: number;
  readonly make: (engine: Engine) => void;
}

/**
 * A document at one moment, outside the engine, and every change since. A new
 * engine makes the workbook again from it after the old one stopped, whose
 * memory can hold half a change.
 */
export class KeptDocument<Engine> {
  readonly changes: Transaction[] = [];
  /** Everything else that changed the engine, in the order in which it came. */
  readonly steps: StepBetween<Engine>[] = [];
  private clock: StepBetween<Engine> | null = null;
  /** The changes that the data source or another person sent. */
  readonly others = new WeakSet<Transaction>();
  private weight = 0;
  private lacks_read_cells = false;
  private is_packed = false;

  /**
   * `snapshot` is everything but the cells. `cells` holds those as the engine
   * writes them itself, with what it knows of them, and names the sheets by
   * their `handles`. Of the rows that come from a server, it holds the `known`.
   */
  constructor(
    readonly snapshot: WorkbookSnapshot,
    readonly handles: SheetHandles,
    readonly known: KnownCells,
    private cells: Blob,
    /** How often a store had loaded rows by then. */
    private readonly loads: number,
  ) {}

  /** Whether the document should be copied anew at the next quiet moment. */
  get isOutdated(): boolean {
    return this.lacks_read_cells || this.weight > WEIGHT_MAX;
  }

  /** Takes a change that was made completely, its calculation included, after `loads` loads. */
  add(change: Transaction, loads: number, is_from_others: boolean): void {
    this.changes.push(change);
    if (is_from_others) this.others.add(change);
    this.weight += weightOf(change.patches);
    // A cut or a sort needs its rows, which can have come after the copy.
    this.lacks_read_cells ||=
      loads !== this.loads && change.patches.some((patch) => cellsReadToApply(patch).length > 0);
  }

  /** Takes a call that changed the engine without a change of the document, and holds `cells`. */
  addStep(make: (engine: Engine) => void, cells = 0): StepBetween<Engine> {
    const step = { after: this.changes.length, make };
    this.steps.push(step);
    this.weight += OPERATION_WEIGHT + cells;
    return step;
  }

  /** As {@link addStep}, for a new time, which makes the one before it needless. */
  setClock(make: (engine: Engine) => void): void {
    const before = this.steps.findIndex((step) => step === this.clock);
    if (before >= 0) this.steps.splice(before, 1);
    this.clock = this.addStep(make);
  }

  /** Takes out and returns the changes from `end` on. */
  cut(end: number): readonly Transaction[] {
    const later = this.changes.splice(end);
    for (const { patches } of later) this.weight -= weightOf(patches);
    for (const step of this.steps) step.after = Math.min(step.after, end);
    return later;
  }

  /** Makes the cells take less memory. The browser does it beside the page. */
  async pack(): Promise<void> {
    this.cells = await through(this.cells, new CompressionStream("gzip"));
    this.is_packed = true;
  }

  async cellBytes(): Promise<Uint8Array> {
    const cells = this.is_packed
      ? await through(this.cells, new DecompressionStream("gzip"))
      : this.cells;
    return new Uint8Array(await cells.arrayBuffer());
  }
}

/** An app's page can be a proxy, as Vue's `reactive` makes them, which `structuredClone` refuses. */
export function copyOfPage({ start, columns, rows }: DataSourcePage): DataSourcePage {
  const keys = columns.flatMap((band) => band.keys);
  return {
    start,
    columns: plain_copy(columns),
    rows: rows.map((row) => Object.fromEntries(keys.map((key) => [key, plain_copy(row[key]!)]))),
  };
}

function plain_copy<Value>(value: Value): Value {
  if (Array.isArray(value)) return value.map(plain_copy) as Value;
  if (typeof value !== "object" || value === null || value instanceof Date) return value;
  const fields = Object.entries(value).map(([key, field]) => [key, plain_copy(field)]);
  return Object.fromEntries(fields) as Value;
}

export function weightOf(operations: readonly DocumentOp[]): number {
  let weight = operations.length * OPERATION_WEIGHT;
  for (const operation of operations) {
    if (operation.op === "setRange") weight += operation.cells.length;
    else if (operation.op === "setBlock") weight += operation.block.values.length;
  }
  return weight;
}

function through(bytes: Blob, by: CompressionStream | DecompressionStream): Promise<Blob> {
  return new Response(bytes.stream().pipeThrough(by)).blob();
}
