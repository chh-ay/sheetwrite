import { expect, test } from "bun:test";

import {
  type AxisChange,
  axisChange,
  type ChangeSequence,
  crossLines,
  isSwap,
  movedOperations,
  movedReverse,
  type LineOperation,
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

const as_changes = (operations: readonly LineOperation[]): AxisChange[] =>
  operations.map((operation) => axisChange(operation)!);

const sheet = "a";

/** Every insert of one or two lines, delete and move on the sheet. */
function line_operations(): LineOperation[] {
  const operations: LineOperation[] = [];
  for (let at = 0; at <= LINES; at++) {
    for (const count of [1, 2]) operations.push({ op: "addRows", sheet, at, count });
    for (let count = 1; at + count <= LINES; count++) {
      operations.push({ op: "removeRows", sheet, at, count });
      for (let to = 0; to + count <= LINES; to++) {
        if (to !== at) operations.push({ op: "moveRows", sheet, from: at, count, to });
      }
    }
  }
  return operations;
}

function reverse_of(operation: LineOperation): LineOperation {
  switch (operation.op) {
    case "addRows":
      return { ...operation, op: "removeRows" };
    case "removeRows":
      return { ...operation, op: "addRows" };
    case "moveRows":
      return { ...operation, from: operation.to, to: operation.from };
    default:
      throw new Error("The test only edits rows");
  }
}

/** Whether both moves take a line that the other one takes, or one lands between lines of the other. */
function move_the_same_lines(own: LineOperation, their: LineOperation): boolean {
  if (own.op !== "moveRows" || their.op !== "moveRows") return false;

  const lines = Array.from({ length: LINES }, (_, index) => index);
  const block = ({ from, count }: { from: number; count: number }) =>
    lines.slice(from, from + count);
  const [mine, other] = [block(own), block(their)];
  const stays_together = (moved: number[], move: LineOperation) => {
    const after = lines_after(lines.map(String), as_changes([move]), "").map(Number);
    const places = moved.map((line) => after.indexOf(line));
    return Math.max(...places) - Math.min(...places) === moved.length - 1;
  };

  return (
    mine.some((line) => other.includes(line)) ||
    !stays_together(mine, their) ||
    !stays_together(other, own)
  );
}

test("my edit of rows and a peer's end in the same sheet in either order, and mine can be undone", () => {
  const start = Array.from({ length: LINES }, (_, index) => `line ${index}`);
  const wrong: string[] = [];
  const crossed = new Map<string, number>();

  for (const own of line_operations()) {
    for (const their of line_operations()) {
      const pair = `${own.op} ${their.op}`;
      const theirs = as_changes([their]);
      const crossing = crossLines(own, theirs);
      if (!crossing) {
        if (!move_the_same_lines(own, their))
          wrong.push(`given up: ${own.op} ${JSON.stringify([own, their])}`);
        crossed.set(`${pair} given up`, (crossed.get(`${pair} given up`) ?? 0) + 1);
        continue;
      }

      crossed.set(pair, (crossed.get(pair) ?? 0) + 1);
      const what = `${JSON.stringify(own)} ${JSON.stringify(their)}`;
      const theirs_first = lines_after(start, theirs, "theirs");
      const both = lines_after(theirs_first, as_changes(movedOperations(own, crossing)), "mine");
      const ours_first = lines_after(start, as_changes([own]), "mine");
      if (lines_after(ours_first, crossing.theirs_after, "theirs").join() !== both.join()) {
        wrong.push(what);
      }

      const undone = lines_after(both, as_changes(movedReverse(reverse_of(own), crossing)), "back");
      const expected = theirs_first.map((line) => (both.includes(line) ? line : "back"));
      if (undone.join() !== expected.join()) wrong.push(`undo of ${what}`);
    }
  }

  expect(wrong.slice(0, 10)).toEqual([]);
  // Only two moves of the same rows have no exact order.
  expect([...crossed.keys()].filter((pair) => pair.endsWith("given up"))).toEqual([
    "moveRows moveRows given up",
  ]);
  expect(crossed.size).toBe(10);
});

test("the columns of an undone delete return in the order a peer's move gave them", () => {
  const column = (key: string) => ({ key, header: key, width: 80, type: "general" as const });
  const move = axisChange({ op: "moveColumns", sheet: "a", from: 0, count: 2, to: 2 })!;
  const crossing = crossLines({ op: "removeColumns", sheet: "a", at: 1, count: 2 }, [move])!;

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
