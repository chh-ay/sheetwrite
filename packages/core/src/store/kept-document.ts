import { cellsReadToApply } from "../operation-facts.js";
import type { Column } from "../types/cell.js";
import type { SheetId } from "../types/coordinates.js";
import type { DocumentOp, WorkbookSnapshot } from "../types/document.js";
import type { Transaction } from "../types/transaction.js";
import type { SheetHandles } from "./sheet-registry.js";
import type { KnownCells } from "./unloaded-cells.js";

/** The document is copied anew when the changes since weigh more than this. */
const WEIGHT_MAX = 200_000;

/** Of one operation, beside a weight of 1 for each cell that it holds. */
const OPERATION_WEIGHT = 10;

/** What an engine can be told between two changes. */
interface ToldEngine {
  acknowledgeOperations(operations: readonly DocumentOp[], revision?: bigint): void;
  ensureColumns(sheet: SheetId, columns: readonly Column[]): void;
}

/** What the engine was told when `after` changes were made. */
interface StepBetween {
  after: number;
  readonly make: (engine: ToldEngine) => void;
}

/**
 * A document at one moment, outside the engine, and every change since. A new
 * engine makes the workbook again from it after the old one stopped, whose
 * memory can hold half a change.
 */
export class KeptDocument {
  readonly changes: Transaction[] = [];
  /** In the order in which they came. */
  readonly steps: StepBetween[] = [];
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
    this.weight += weight_of(change.patches);
    // A cut or a sort needs its rows, which can have come after the copy.
    this.lacks_read_cells ||=
      loads !== this.loads && change.patches.some((patch) => cellsReadToApply(patch).length > 0);
  }

  /** An edit that is saved gives way to newer values of the data source, in a new engine too. */
  confirm(operations: readonly DocumentOp[], revision: bigint | undefined): void {
    const make = (engine: ToldEngine) => engine.acknowledgeOperations(operations, revision);
    this.steps.push({ after: this.changes.length, make });
    this.weight += weight_of(operations);
  }

  /** Columns that nobody's change added, though later changes can write into them. */
  widen(sheet: SheetId, columns: readonly Column[]): void {
    const kept = structuredClone(columns);
    const make = (engine: ToldEngine) => engine.ensureColumns(sheet, structuredClone(kept));
    this.steps.push({ after: this.changes.length, make });
    this.weight += OPERATION_WEIGHT;
  }

  /** Takes out and returns the changes from `end` on. */
  cut(end: number): readonly Transaction[] {
    const later = this.changes.splice(end);
    for (const { patches } of later) this.weight -= weight_of(patches);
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

function weight_of(operations: readonly DocumentOp[]): number {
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
