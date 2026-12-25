import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet, Workbook } from "./types/document.js";

/**
 * Tells a person that merged cells of theirs were split, because they met a table
 * that someone else made. Excel has no merged cells in a table.
 */
export class LostMerges {
  /** Edits that wait for the server apply again and again, and one message is enough. */
  private readonly told = new Set<string>();

  constructor(
    private readonly store: () => { getWorkbook(): Workbook },
    private readonly host: { notify(options: { message: string }): unknown },
  ) {}

  /** Applies edits that come from outside. `areOwn` is for the person's own, which waited. */
  watch<Outcome>(
    operations: readonly DocumentOp[],
    areOwn: boolean,
    apply: () => Outcome,
  ): Outcome {
    const before = areOwn ? [] : this.before(operations);
    const outcome = apply();

    const lost = new Set<SheetId>();
    for (const { id, merge_count, tables } of before) {
      const sheet = this.sheet(id);
      const has_fewer = (sheet?.merges?.length ?? 0) < merge_count;
      if (has_fewer && sheet?.tables !== tables) lost.add(id);
    }
    if (areOwn) this.add_lost_of_own(operations, lost);

    for (const sheet_id of lost) {
      const name = this.sheet(sheet_id)?.name;
      if (name === undefined) continue;
      this.host.notify({
        message: `Merged cells on "${name}" are in someone else's table now, so they were split. Cells in a table can't be merged.`,
      });
    }

    return outcome;
  }

  /** The sheets where these edits can put a table and a merge onto each other. */
  private before(operations: readonly DocumentOp[]) {
    const sheets = new Set<SheetId>();
    for (const operation of operations) {
      if (operation.op === "addTable") sheets.add(operation.table.range.sheet);
      if (operation.op === "updateTable" || operation.op === "moveRows") {
        sheets.add(operation.sheet);
      }
    }

    return [...sheets].map((id) => {
      const sheet = this.sheet(id);

      return { id, merge_count: sheet?.merges?.length ?? 0, tables: sheet?.tables };
    });
  }

  private add_lost_of_own(operations: readonly DocumentOp[], lost: Set<SheetId>): void {
    for (const operation of operations) {
      if (operation.op !== "addMerge") continue;

      const { r0, c0, r1, c1 } = operation.merge;
      const key = [operation.sheet, r0, c0, r1, c1].join(" ");
      const is_there = this.sheet(operation.sheet)?.merges?.some(
        (merge) => merge.r0 === r0 && merge.c0 === c0 && merge.r1 === r1 && merge.c1 === c1,
      );
      if (is_there) this.told.delete(key);
      else if (!this.told.has(key)) {
        this.told.add(key);
        lost.add(operation.sheet);
      }
    }
  }

  private sheet(id: SheetId): Sheet | undefined {
    return this.store()
      .getWorkbook()
      .sheets.find((sheet) => sheet.id === id);
  }
}
