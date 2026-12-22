import { expect, test } from "bun:test";

import {
  type AxisChange,
  axisChange,
  type ChangeSequence,
  crossResize,
  isSwap,
  movedOperations,
  movedReverse,
  type ResizeOperation,
} from "../src/axis-resize.js";

const LINES = 7;

/** The lines of a sheet after `changes`; new lines are called after `inserted`. */
function lines_after(start: readonly string[], changes: ChangeSequence, inserted: string) {
  const lines = [...start];
  for (const change of changes) {
    const { at } = change;
    if (isSwap(change)) {
      const first = lines.splice(at, change.first);
      lines.splice(at + change.second, 0, ...first);
    } else if (change.delta < 0) {
      lines.splice(at, -change.delta);
    } else {
      lines.splice(at, 0, ...Array.from({ length: change.delta }, () => inserted));
    }
  }
  return lines;
}

const as_changes = (operations: readonly ResizeOperation[]): AxisChange[] =>
  operations.map((operation) => axisChange(operation)!);

test("an insert or delete and a peer's move end in the same sheet in either order", () => {
  const sheet = Array.from({ length: LINES }, (_, index) => `line ${index}`);
  const wrong: string[] = [];
  let crossed = 0;

  for (const op of ["addRows", "removeRows"] as const) {
    for (let at = 0; at <= LINES; at++) {
      for (let count = 1; count <= (op === "addRows" ? 2 : LINES - at); count++) {
        for (let from = 0; from < LINES; from++) {
          for (let moved = 1; from + moved <= LINES; moved++) {
            for (let to = 0; to + moved <= LINES; to++) {
              if (from === to) continue;
              const own: ResizeOperation = { op, sheet: "a", at, count };
              const move = axisChange({ op: "moveRows", sheet: "a", from, count: moved, to })!;
              const crossing = crossResize(own, [move]);
              const ours = as_changes(movedOperations(own, crossing));

              const ours_first = lines_after(sheet, as_changes([own]), "new");
              const theirs_first = lines_after(sheet, [move], "new");
              const both = lines_after(theirs_first, ours, "new");
              crossed++;
              if (lines_after(ours_first, crossing.theirs_after, "new").join() !== both.join()) {
                wrong.push(`${op} ${count} at ${at}, move ${moved} from ${from} to ${to}`);
              }

              const back: ResizeOperation = {
                op: op === "addRows" ? "removeRows" : "addRows",
                sheet: "a",
                at,
                count,
              };
              const undone = lines_after(both, as_changes(movedReverse(back, crossing)), "back");
              const expected = theirs_first.map((line) =>
                op === "removeRows" && !both.includes(line) ? "back" : line,
              );
              if (undone.join() !== expected.join()) {
                wrong.push(`undo of ${op} ${count} at ${at}, move ${moved} from ${from} to ${to}`);
              }
            }
          }
        }
      }
    }
  }

  expect(crossed).toBeGreaterThan(4_000);
  expect(wrong).toEqual([]);
});

test("the columns of an undone delete return in the order a peer's move gave them", () => {
  const column = (key: string) => ({ key, header: key, width: 80, type: "general" as const });
  const move = axisChange({ op: "moveColumns", sheet: "a", from: 0, count: 2, to: 2 })!;
  const crossing = crossResize({ op: "removeColumns", sheet: "a", at: 1, count: 2 }, [move]);

  // a b c d: I delete b and c, and the peer turns the sheet into c d a b.
  const back = movedReverse(
    { op: "addColumns", sheet: "a", at: 1, columns: [column("b"), column("c")] },
    crossing,
  );
  const lines = ["d", "a"];
  for (const operation of back) {
    if (operation.op !== "addColumns") continue;
    lines.splice(operation.at, 0, ...operation.columns.map(({ key }) => key));
  }

  expect(lines).toEqual(["c", "d", "a", "b"]);
});
