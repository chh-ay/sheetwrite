import { expect, it } from "bun:test";

import { UnconfirmedEdits } from "../src/mutation-revision-index.js";
import { registerGridTransactionAdmission } from "../src/transaction-admission.js";
import type { DocumentOp, Grid } from "../src/types.js";

type RowEdit = Extract<DocumentOp, { op: "addRows" | "removeRows" | "moveRows" }>;

/** The same edit on a list with one entry per row. */
function apply(rows: Array<number | null>, edit: RowEdit): void {
  if (edit.op === "addRows") {
    rows.splice(edit.at, 0, ...Array.from({ length: edit.count }, () => null));
  } else if (edit.op === "removeRows") rows.splice(edit.at, edit.count);
  else rows.splice(edit.to, 0, ...rows.splice(edit.from, edit.count));
}

it("finds each row on the server through any row changes that it doesn't have", () => {
  let state = 7;
  const roll = (end: number) => {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    return (state >>> 8) % end;
  };

  for (let story = 0; story < 2_000; story += 1) {
    const rows: Array<number | null> = Array.from({ length: 30 }, (_, row) => row);
    const operations = Array.from({ length: roll(6) }, (): RowEdit => {
      const count = 1 + roll(3);
      const at = roll(rows.length - count);
      const edits: RowEdit[] = [
        { op: "addRows", sheet: "s", at, count },
        { op: "removeRows", sheet: "s", at, count },
        { op: "moveRows", sheet: "s", from: at, count, to: roll(rows.length - count + 1) },
      ];
      const edit = edits[roll(3)]!;
      apply(rows, edit);
      return edit;
    });
    const grid = {} as Grid;
    registerGridTransactionAdmission(grid, {
      reserve: () => ({ ok: true, reservation: { cancel() {}, finish() {} } }),
      unconfirmed: () => [{ operations, status: "pending" }],
      unconfirmedRowChanges: () => [{ operations, status: "pending" }],
    });

    const edits = new UnconfirmedEdits(grid);
    const found: Array<number | null> = [];
    while (found.length < rows.length) {
      const { start, count } = edits.serverRows("s", found.length, rows.length - found.length);
      expect(count).toBeGreaterThan(0);
      for (let row = 0; row < count; row += 1) found.push(start === null ? null : start + row);
    }
    expect(found).toEqual(rows);
  }
});
