import { cellsReadToApply, patchSheetId } from "./operation-facts.js";
import { rowSourceOf, storeEngine } from "./store/engine-registry.js";
import { normalizedRange } from "./store/ranges.js";
import type { Range, SheetId } from "./types/coordinates.js";
import type { DocumentOp, MutationIssue } from "./types/document.js";
import type { Grid } from "./types/grid.js";
import type { Notice } from "./types/notice.js";
import type { SyncMutationRecord } from "./types/transaction.js";

/** Cells that the source is asked for to show stored edits. An edit that needs more waits for its save. */
const CELLS_TO_LOAD_MAX = 100_000;

/** Rows mostly come faster than this, and then nobody needs a notice. */
const NOTICE_DELAY_MS = 1_000;

const NOTICE =
  "Changes from your last visit are still waiting to be saved, and some aren't on the screen yet. " +
  "They aren't lost: each appears when its rows are loaded or when it is saved.";

/** `null` for an operation of the whole workbook. */
type EditedSheets = ReadonlySet<SheetId> | null;

interface WaitingEdit {
  readonly record: SyncMutationRecord;
  readonly sheets: EditedSheets;
  /** The grid refused it. It only appears when the server has confirmed it. */
  isRefused: boolean;
}

/**
 * Edits from the storage that aren't on the screen yet. An edit needs the cells it changes:
 * applied to cells that no page has brought, a cut is refused and a format is lost when the page
 * comes. So each waits for its rows, in order with the other edits of its sheets. The queue sends
 * it regardless, and its confirmation applies it when it is still waiting then.
 */
export class RestoredEdits {
  private waiting: WaitingEdit[] = [];
  /** Edits that the server may have already. The rows can contain them, so they are never applied. */
  private readonly unclear = new Set<SyncMutationRecord>();
  private notice: Notice | null = null;
  private notice_timer: ReturnType<typeof setTimeout> | undefined;
  private stop_listening: (() => void) | null = null;

  constructor(
    private readonly grid: Grid,
    /** Applies the edit to the grid; false when the grid refuses it. */
    private readonly apply: (record: SyncMutationRecord) => boolean,
  ) {}

  get ids(): readonly string[] {
    return this.waiting.map(({ record }) => record.clientMutationId);
  }

  /** Those of `records` that the grid has applied. */
  shownOf(records: readonly SyncMutationRecord[]): readonly SyncMutationRecord[] {
    if (this.is_done) return records;
    const unseen = new Set([...this.unclear, ...this.waiting.map(({ record }) => record)]);
    return records.filter((record) => !unseen.has(record));
  }

  has(record: SyncMutationRecord): boolean {
    return this.waiting.some((edit) => edit.record === record);
  }

  /** Shows what it can of `records` now, and the rest when their rows come. */
  restore(
    records: readonly SyncMutationRecord[],
    unclear: readonly SyncMutationRecord[] = [],
  ): void {
    for (const record of unclear) this.unclear.add(record);
    this.waiting = records.map((record) => ({
      record,
      sheets: edited_sheets(record.operations),
      isRefused: false,
    }));
    this.show();
    if (this.is_done) return;

    const loads = storeEngine(this.grid.store)?.loads;
    this.stop_listening = loads?.onPageLoaded(() => this.show()) ?? null;
    this.notice_timer = setTimeout(() => {
      this.notice = this.grid.notify({ message: NOTICE, kind: "warning", duration: 0 });
    }, NOTICE_DELAY_MS);
  }

  /** `record` left the queue. */
  remove(record: SyncMutationRecord): void {
    if (!this.unclear.delete(record) && !this.has(record)) return;
    this.waiting = this.waiting.filter((edit) => edit.record !== record);
    this.show();
  }

  /** Why new `operations` can't be made on top of edits that the user doesn't see. */
  refusal(operations: readonly DocumentOp[]): MutationIssue | null {
    if (this.waiting.length === 0) return null;
    const index = operations.findIndex((operation) => {
      const sheets = edited_sheets([operation]);
      return this.waiting.some((edit) => share_a_sheet(edit.sheets, sheets));
    });
    if (index < 0) return null;
    return {
      kind: "invalid-operation",
      severity: "error",
      operationIndex: index,
      message: "Changes from your last visit aren't on this sheet yet. Try again when they are.",
    };
  }

  private get is_done(): boolean {
    return this.waiting.length === 0 && this.unclear.size === 0;
  }

  destroy(): void {
    this.waiting = [];
    this.unclear.clear();
    this.finish();
  }

  private show(): void {
    const left: WaitingEdit[] = [];
    for (const edit of this.waiting) {
      const is_first = !left.some((earlier) => share_a_sheet(earlier.sheets, edit.sheets));
      // While it is sent, the page that brings its rows can contain it already.
      const can_apply = is_first && !edit.isRefused && edit.record.status === "pending";
      if (can_apply && this.has_rows(edit.record.operations)) {
        if (this.apply(edit.record)) continue;
        edit.isRefused = true;
      }
      left.push(edit);
    }

    this.waiting = left;
    if (this.is_done) this.finish();
  }

  /** Whether all cells that `operations` change are there; asks for them when they aren't. */
  private has_rows(operations: readonly DocumentOp[]): boolean {
    const loads = storeEngine(this.grid.store)?.loads;
    if (!loads) return true;

    let cell_count = 0;
    const missing: Range[] = [];
    for (const range of operations.flatMap(changed_cells)) {
      const ranges = loads.within(range, Number.POSITIVE_INFINITY)?.ranges ?? [];
      for (const { start, end } of ranges) {
        cell_count += (end.row - start.row + 1) * (end.col - start.col + 1);
      }
      missing.push(...ranges);
    }

    if (cell_count > 0 && cell_count <= CELLS_TO_LOAD_MAX) {
      for (const { sheet, start, end } of missing) {
        if (sheet !== this.grid.getActiveSheet()) continue;
        const count = end.col - start.col + 1;
        const columns = Array.from({ length: count }, (_, column) => start.col + column);
        rowSourceOf(this.grid.store)?.ensureLoaded(start.row, end.row + 1, columns);
      }
    }
    return missing.length === 0;
  }

  private finish(): void {
    this.stop_listening?.();
    this.stop_listening = null;
    clearTimeout(this.notice_timer);
    this.notice?.dismiss();
    this.notice = null;
  }
}

function changed_cells(operation: DocumentOp): readonly Range[] {
  switch (operation.op) {
    case "set": {
      const { sheet, row, col } = operation.addr;
      return [{ sheet, start: { row, col }, end: { row, col } }];
    }
    case "setRange":
    case "setBlock":
    case "restoreBlock":
      return [normalizedRange(operation.range)];
    default: {
      // Moved lines take unread cells along, so they need none.
      const read = cellsReadToApply(operation);
      return read === "sheet" ? [] : read;
    }
  }
}

function edited_sheets(operations: readonly DocumentOp[]): EditedSheets {
  const sheets = new Set<SheetId>();
  for (const operation of operations) {
    const sheet = patchSheetId(operation);
    if (sheet === null) return null;
    sheets.add(sheet);
    if (operation.op === "moveCells") sheets.add(operation.to.sheet);
  }
  return sheets;
}

function share_a_sheet(left: EditedSheets, right: EditedSheets): boolean {
  if (left === null || right === null) return true;
  for (const sheet of left) if (right.has(sheet)) return true;
  return false;
}
