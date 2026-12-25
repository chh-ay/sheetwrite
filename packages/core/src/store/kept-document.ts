import type { WorkbookSnapshot } from "../types/document.js";
import type { Transaction } from "../types/transaction.js";
import type { SheetHandles } from "./sheet-registry.js";

/** The document is copied anew when the changes since hold more operations than this. */
const OPERATIONS_MAX = 20_000;

/**
 * A document at one moment, outside the engine, and every change since. A new
 * engine makes the workbook again from it after the old one stopped, whose
 * memory can hold half a change.
 */
export class KeptDocument {
  readonly changes: Transaction[] = [];
  private operations = 0;
  private is_packed = false;

  /**
   * `snapshot` is everything but the cells. `cells` holds those as the engine
   * writes them itself, with what it knows of them, and names the sheets by
   * their `handles`.
   */
  constructor(
    readonly snapshot: WorkbookSnapshot,
    readonly handles: SheetHandles,
    private cells: Blob,
  ) {}

  get isLong(): boolean {
    return this.operations > OPERATIONS_MAX;
  }

  /** Takes a change that was made completely, its calculation included. */
  add(change: Transaction): void {
    this.changes.push(change);
    this.operations += change.patches.length;
  }

  /** Takes out and returns the changes from `end` on. */
  cut(end: number): readonly Transaction[] {
    const later = this.changes.splice(end);
    for (const { patches } of later) this.operations -= patches.length;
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

function through(bytes: Blob, by: CompressionStream | DecompressionStream): Promise<Blob> {
  return new Response(bytes.stream().pipeThrough(by)).blob();
}
