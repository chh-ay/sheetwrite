import { beforeAll, describe, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { initSheetwrite, releaseEngineMemory, SheetwriteStore } from "../src/index.js";
import { encodeRowOrder } from "../src/row-order.js";
import type { Range } from "../src/types/coordinates.js";
import type { DocumentOp } from "../src/types/document.js";

beforeAll(async () => {
  await initSheetwrite();
});

const [ROWS, COLUMNS] = [10, 4];
const column = (key: string) => ({ key, header: key, width: 80, type: "general" as const });
const at = (row: number, col: number) => ({ sheet: "a", row, col });
const area = (r0: number, c0: number, r1: number, c1: number): Range => ({
  sheet: "a",
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});
const type = (row: number, col: number, value: string | null): DocumentOp => ({
  op: "set",
  addr: at(row, col),
  value: { kind: "literal", value },
});
const clear = (range: Range): DocumentOp => ({ op: "clearRange", range });
const insert_rows = (first: number, count: number): DocumentOp => ({
  op: "addRows",
  sheet: "a",
  at: first,
  count,
});

/** A sheet whose cells hold their own address, such as `2,1`. */
function open_document() {
  const store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [
      {
        id: "a",
        name: "Data",
        rowCount: ROWS,
        columns: Array.from({ length: COLUMNS }, (_, index) => column(`c${index}`)),
      },
    ],
  });
  store.applyTransaction({
    patches: Array.from({ length: ROWS * COLUMNS }, (_, index) => {
      const [row, col] = [Math.floor(index / COLUMNS), index % COLUMNS];
      return type(row, col, `${row},${col}`);
    }),
  });

  const messages: string[] = [];
  const steps: (readonly [string, number])[] = [];
  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => messages.push(...issues.map(({ message }) => message)),
    onHistoryApplied: (_patches, { direction, spared }) => steps.push([direction, spared]),
  });

  return {
    messages,
    steps,
    controller,
    me: (...operations: DocumentOp[]) =>
      expect(controller.commit(operations, "api").status).toBe("applied"),
    peer: (...operations: DocumentOp[]) =>
      expect(controller.applyRemoteOperations(operations).status).toBe("applied"),
    value: (row: number, col: number) => store.getCell(at(row, col)).resolved,
    cells: () =>
      Array.from({ length: store.getWorkbook().sheets[0]!.rowCount }, (_, row) =>
        Array.from({ length: COLUMNS }, (_cell, col) => store.getCell(at(row, col)).resolved),
      ),
  };
}

describe("undo and redo leave a cell alone that someone else has written since", () => {
  test("when I typed in it", () => {
    const { me, peer, controller, value, steps } = open_document();
    me(type(2, 1, "mine"));
    peer(type(2, 1, "theirs"));

    controller.undo();
    expect(value(2, 1)).toBe("theirs");
    controller.redo();
    expect(value(2, 1)).toBe("theirs");
    controller.undo();
    expect(value(2, 1)).toBe("theirs");
    expect(steps).toEqual([
      ["undo", 1],
      ["redo", 0],
      ["undo", 0],
    ]);
  });

  test("a refusal names the first cell from the top, however the others' areas are split", () => {
    const { me, peer, controller, messages, value } = open_document();
    me(insert_rows(4, 3));
    // Theirs, from the bottom up, and a wide area whose first row is empty again.
    peer(type(6, 2, "theirs"), type(5, 3, "theirs"));
    peer({
      op: "setBlock",
      range: area(4, 0, 6, 1),
      block: { rowCount: 3, colCount: 2, values: [null, null, null, null, "theirs", null] },
    });

    controller.undo();
    peer(type(5, 3, null));
    controller.undo();
    expect(messages).toEqual([
      `"Insert Rows" can't be undone while Data!D6 holds what someone else wrote.`,
      `"Insert Rows" can't be undone while Data!A7 holds what someone else wrote.`,
    ]);
    expect(value(6, 2)).toBe("theirs");
  });

  test("also after the engine's memory was released in between", async () => {
    const { me, peer, controller, value, steps } = open_document();
    me(type(2, 1, "mine"), type(5, 0, "mine"));
    me(clear(area(0, 0, 1, 3)));
    peer(insert_rows(0, 2), type(4, 1, "theirs"));
    controller.undo();
    await releaseEngineMemory();

    controller.redo();
    await releaseEngineMemory();
    controller.undo();
    expect([value(2, 0), value(3, 3)]).toEqual(["0,0", "1,3"]);
    controller.undo();
    expect([value(4, 1), value(7, 0)]).toEqual(["theirs", "5,0"]);
    expect(steps).toEqual([
      ["undo", 0],
      ["redo", 0],
      ["undo", 0],
      ["undo", 1],
    ]);
  });

  test("inside an area that I cleared, and the rest comes back", () => {
    const { me, peer, controller, cells, steps } = open_document();
    const before = cells();
    me(clear(area(1, 0, 6, 3)));
    const cleared = cells();
    peer(type(3, 1, "theirs"), type(4, 1, "theirs"), type(6, 3, "theirs"));

    const theirs = (rows: ReturnType<typeof cells>) => {
      for (const [row, col] of [
        [3, 1],
        [4, 1],
        [6, 3],
      ] as const)
        rows[row]![col] = "theirs";
      return rows;
    };

    for (const _round of [1, 2]) {
      controller.undo();
      expect(cells()).toEqual(theirs(structuredClone(before)));
      controller.redo();
      expect(cells()).toEqual(theirs(structuredClone(cleared)));
    }
    expect(steps[0]).toEqual(["undo", 3]);
  });

  test("also in the steps before my inserted row, sort and cut, wherever the cell is by then", () => {
    const { me, peer, controller, cells, value } = open_document();
    me(type(2, 1, "mine"));
    me(insert_rows(0, 1));
    me({
      op: "permuteRows",
      range: area(1, 0, 4, 3),
      encoding: "u32le-base64-v1",
      order: encodeRowOrder(Uint32Array.of(3, 2, 1, 0)),
    });
    me({ op: "moveCells", range: area(2, 1, 2, 1), to: at(9, 3) });
    expect(value(9, 3)).toBe("mine");
    peer(type(9, 3, "theirs"));

    for (const _step of [1, 2, 3, 4]) controller.undo();
    expect(value(2, 1)).toBe("theirs");
    const others = cells()
      .flat()
      .filter((_, index) => index !== 2 * COLUMNS + 1);
    expect(new Set(others).size).toBe(ROWS * COLUMNS - 1);
    expect(others).not.toContain("mine");
  });

  test("a whole column of theirs in rows that I sorted twice", () => {
    const { me, peer, controller, cells } = open_document();
    me(clear(area(0, 0, 9, 3)));
    for (const order of [
      [3, 1, 4, 0, 5, 9, 2, 6, 8, 7],
      [2, 7, 1, 8, 0, 4, 5, 9, 3, 6],
    ]) {
      me({
        op: "permuteRows",
        range: area(0, 0, 9, 3),
        encoding: "u32le-base64-v1",
        order: encodeRowOrder(Uint32Array.from(order)),
      });
    }
    peer(...Array.from({ length: 5 }, (_, row) => type(row, 1, `theirs${row}`)));

    for (const _step of [1, 2, 3]) controller.undo();
    const theirs = cells().map((row) => row[1]);
    expect(theirs.filter((value) => String(value).startsWith("theirs"))).toHaveLength(5);
    // The row that the second sort put first came from row 2, which the first sort took from row 4.
    expect(theirs[4]).toBe("theirs0");
    expect(cells().map((row) => row[0])).toEqual(
      Array.from({ length: ROWS }, (_, row) => `${row},0`),
    );
  });

  test("and still undo what I typed after them", () => {
    const { me, peer, controller, value } = open_document();
    me(type(2, 1, "first"));
    peer(type(2, 1, "theirs"));
    me(type(2, 1, "second"));

    controller.undo();
    expect(value(2, 1)).toBe("theirs");
    controller.undo();
    expect(value(2, 1)).toBe("theirs");
  });
});

/** Undo that would delete what someone else wrote, or put another cell there. */
describe.each<[string, DocumentOp, readonly [number, number], string]>([
  ["the row that I inserted", insert_rows(3, 2), [4, 1], "Data!B5"],
  [
    "the column that I inserted",
    { op: "addColumns", sheet: "a", at: 1, columns: [column("new")] },
    [5, 1],
    "Data!B6",
  ],
  [
    "the place that I cut a cell from",
    { op: "moveCells", range: area(3, 1, 3, 1), to: at(8, 2) },
    [3, 1],
    "Data!B4",
  ],
])("someone else writes in %s", (_name, mine, [row, col], address) => {
  test("undo is refused, and works once the cell is empty again", () => {
    const { me, peer, controller, cells, messages } = open_document();
    const before = cells();
    me(mine);
    peer(type(row, col, "theirs"));
    const state = cells();

    controller.undo();
    expect(cells()).toEqual(state);
    expect(messages).toHaveLength(1);
    expect(messages[0]).toContain(`can't be undone while ${address} holds what someone else wrote`);

    peer(clear(area(row, col, row, col)));
    controller.undo();
    expect(cells()).toEqual(before);
    expect(messages).toHaveLength(1);
  });

  test("the second refusal gives the step up, with the ones before it", () => {
    const { me, peer, controller, cells, messages } = open_document();
    me(type(0, 0, "mine"));
    me(mine);
    peer(type(row, col, "theirs"));
    const state = cells();

    controller.undo();
    expect(controller.canUndo).toBe(true);
    controller.undo();
    expect(cells()).toEqual(state);
    expect(messages[1]).toEndWith("This change and the ones before it can no longer be undone.");
    expect(controller.canUndo).toBe(false);
  });
});

test("an undo that the sheet refuses twice for the same reason is given up", () => {
  const { me, peer, controller, value, messages } = open_document();
  me(type(9, 3, "mine"));
  me({
    op: "permuteRows",
    range: area(0, 0, 3, 3),
    encoding: "u32le-base64-v1",
    order: encodeRowOrder(Uint32Array.of(3, 2, 1, 0)),
  });
  peer({ op: "addMerge", sheet: "a", merge: { r0: 0, c0: 0, r1: 1, c1: 0 } });

  controller.undo();
  expect(messages).toEqual(["We can't do that to a merged cell."]);
  expect(controller.canUndo).toBe(true);
  controller.undo();
  expect(messages[1]).toContain("can no longer be undone");
  expect(value(0, 1)).toBe("3,1");
  expect(controller.canUndo).toBe(false);
});

test("undo is refused for a cell in the first of two rows that I inserted at once", () => {
  const { me, peer, controller, cells, messages } = open_document();
  me(clear(area(0, 0, 9, 3)));
  const before = cells();
  // My second insert puts the first one on row 9.
  me(insert_rows(8, 1), insert_rows(2, 1));
  peer(type(9, 1, "theirs"));
  const state = cells();

  controller.undo();
  expect(cells()).toEqual(state);
  expect(messages).toHaveLength(1);
  expect(messages[0]).toContain("Data!B10 holds what someone else wrote");

  peer(clear(area(9, 1, 9, 1)));
  controller.undo();
  expect(cells()).toEqual(before);
});

test("redo leaves alone what someone else sorted into my cells", () => {
  const { me, peer, controller, cells } = open_document();
  me(clear(area(2, 2, 3, 2)));
  peer(type(6, 2, "theirs"), { op: "removeRows", sheet: "a", at: 4, count: 1 });
  controller.undo();

  // Their sort puts row 6, which holds their text, on row 3.
  peer({
    op: "permuteRows",
    range: area(0, 0, 8, 3),
    encoding: "u32le-base64-v1",
    order: encodeRowOrder(Uint32Array.of(0, 1, 5, 2, 3, 4, 6, 7, 8)),
  });
  const sorted = cells();
  expect(sorted[2]![2]).toBe("theirs");

  controller.redo();
  expect(cells()).toEqual(sorted);
});

test("undo leaves alone what someone else sorted into my cell", () => {
  const { me, peer, controller, cells } = open_document();
  me(type(2, 2, "mine"));
  peer(type(5, 2, "theirs"));
  peer({
    op: "permuteRows",
    range: area(0, 0, 9, 3),
    encoding: "u32le-base64-v1",
    order: encodeRowOrder(Uint32Array.of(0, 1, 5, 2, 3, 4, 6, 7, 8, 9)),
  });
  const sorted = cells();
  expect(sorted[2]![2]).toBe("theirs");

  controller.undo();
  expect(cells()).toEqual(sorted);
});

test("a refusal counts only until the undo has worked", () => {
  const { me, peer, controller, value } = open_document();
  me(insert_rows(3, 1));
  peer(type(3, 1, "theirs"));
  controller.undo();
  peer(clear(area(3, 1, 3, 1)));
  controller.undo();
  controller.redo();

  peer(type(3, 1, "theirs"));
  controller.undo();
  expect(value(3, 1)).toBe("theirs");
  expect(controller.canUndo).toBe(true);
});

test("a refused undo works once the other person takes their merge away", () => {
  const { me, peer, controller, cells, messages } = open_document();
  const before = cells();
  me({
    op: "permuteRows",
    range: area(0, 0, 3, 3),
    encoding: "u32le-base64-v1",
    order: encodeRowOrder(Uint32Array.of(3, 2, 1, 0)),
  });
  const sorted = cells();
  const merge = { r0: 0, c0: 0, r1: 1, c1: 0 };
  peer({ op: "addMerge", sheet: "a", merge });

  controller.undo();
  expect(messages).toEqual(["We can't do that to a merged cell."]);

  peer({ op: "removeMerge", sheet: "a", merge });
  controller.undo();
  expect(cells()).toEqual(before);
  expect(messages).toHaveLength(1);

  controller.redo();
  expect(cells()).toEqual(sorted);
});
