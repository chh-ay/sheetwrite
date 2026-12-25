import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet, Workbook } from "./types/document.js";

interface Store {
  getWorkbook(): Workbook;
}

/**
 * Tells a person that merged cells of theirs were split, because they met a table
 * that someone else made. Excel has no merged cells in a table.
 */
export class LostMerges {
  /** Edits that wait for the server apply again and again, and one message is enough. */
  private readonly told = new Set<string>();

  constructor(private readonly notify: (message: string) => void) {}

  /** Applies edits that come from outside. `areOwn` is for the person's own, which waited. */
  watch<Outcome>(
    store: Store,
    operations: readonly DocumentOp[],
    areOwn: boolean,
    apply: () => Outcome,
  ): Outcome {
    const before = areOwn ? [] : state_before(store, operations);
    const outcome = apply();

    const lost = new Set<SheetId>();
    for (const { id, merge_count, tables } of before) {
      const sheet = sheet_of(store, id);
      const has_fewer = (sheet?.merges?.length ?? 0) < merge_count;
      if (has_fewer && sheet?.tables !== tables) lost.add(id);
    }
    if (areOwn) this.add_lost_of_own(store, operations, lost);

    for (const sheet_id of lost) {
      const name = sheet_of(store, sheet_id)?.name;
      if (name === undefined) continue;
      this.notify(
        `Merged cells on "${name}" are in someone else's table now, so they were split. Cells in a table can't be merged.`,
      );
    }

    return outcome;
  }

  private add_lost_of_own(
    store: Store,
    operations: readonly DocumentOp[],
    lost: Set<SheetId>,
  ): void {
    for (const operation of operations) {
      if (operation.op !== "addMerge") continue;

      const { r0, c0, r1, c1 } = operation.merge;
      const key = [operation.sheet, r0, c0, r1, c1].join(" ");
      const is_there = sheet_of(store, operation.sheet)?.merges?.some(
        (merge) => merge.r0 === r0 && merge.c0 === c0 && merge.r1 === r1 && merge.c1 === c1,
      );
      const is_on_table = sheet_of(store, operation.sheet)?.tables?.some(
        ({ range: { start, end } }) =>
          start.row <= r1 && r0 <= end.row && start.col <= c1 && c0 <= end.col,
      );
      if (is_there) this.told.delete(key);
      else if (is_on_table && !this.told.has(key)) {
        this.told.add(key);
        lost.add(operation.sheet);
      }
    }
  }
}

function sheet_of(store: Store, id: SheetId): Sheet | undefined {
  return store.getWorkbook().sheets.find((sheet) => sheet.id === id);
}

/** The sheets where these edits can put a table and a merge onto each other. */
function state_before(store: Store, operations: readonly DocumentOp[]) {
  const sheets = new Set<SheetId>();
  for (const operation of operations) {
    if (operation.op === "addTable") sheets.add(operation.table.range.sheet);
    if (operation.op === "updateTable") sheets.add(operation.sheet);
    if (operation.op === "moveRows") {
      // A row that lands in a merge splits it, too, but not because of a table.
      const { sheet, from, count } = operation;
      const has_merge = sheet_of(store, sheet)?.merges?.some(
        ({ r0, r1 }) => from <= r0 && r1 < from + count,
      );
      if (has_merge) sheets.add(sheet);
    }
  }

  return [...sheets].map((id) => {
    const sheet = sheet_of(store, id);

    return { id, merge_count: sheet?.merges?.length ?? 0, tables: sheet?.tables };
  });
}
