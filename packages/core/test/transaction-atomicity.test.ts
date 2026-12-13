import { beforeAll, expect, it } from "bun:test";

import { GridImpl, initSheetwrite } from "../src/grid.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { DocumentOp } from "../src/types/document.js";

beforeAll(async () => {
  await initSheetwrite();
});

/** A sheet whose table T covers A1:B3, in a grid. */
function grid_with_table(): { grid: GridImpl; store: SheetwriteStore } {
  installCanvasTestStubs();
  const store = SheetwriteStore.fromSnapshot({
    schemaVersion: 1,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Sales",
        order: 0,
        rowCount: 10,
        columns: ["a", "b", "c"].map((key) => ({
          key,
          header: key,
          width: 100,
          type: "text" as const,
        })),
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 1,
            colCount: 2,
            cells: [
              { rowOffset: 0, colOffset: 0, value: { kind: "literal" as const, value: "A" } },
              { rowOffset: 0, colOffset: 1, value: { kind: "literal" as const, value: "B" } },
            ],
          },
        ],
        tables: [
          {
            id: "t",
            name: "T",
            range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } },
            columns: [
              { id: "1", name: "A" },
              { id: "2", name: "B" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
      },
    ],
  });
  const host = document.createElement("div");
  document.body.appendChild(host);
  return { grid: new GridImpl(host, { workbook: store.getWorkbook() }, store), store };
}

/** Write C6, then move the table's cells down: the engine refuses the move. */
const SET_THEN_REFUSED_MOVE: DocumentOp[] = [
  { op: "set", addr: { sheet: "s1", row: 5, col: 2 }, value: { kind: "literal", value: "first" } },
  {
    op: "moveCells",
    range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 2, col: 1 } },
    to: { sheet: "s1", row: 1, col: 0 },
    shift: true,
  },
];

it("a transaction whose later patch is refused applies none of its patches", () => {
  const { grid, store } = grid_with_table();
  const changes: unknown[] = [];
  store.on("change", (event) => changes.push(event));

  const result = grid.applyTransaction({ patches: SET_THEN_REFUSED_MOVE });

  expect(result).toMatchObject({
    status: "rejected",
    issues: [{ kind: "invalid-operation", operationIndex: 1 }],
  });
  expect(store.getCell({ sheet: "s1", row: 5, col: 2 }).resolved).toBeNull();
  expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("A");
  expect(changes).toEqual([]);
  grid.undo();
  expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("A");
});

it("remote operations whose later patch is refused apply none of them", () => {
  const { grid, store } = grid_with_table();
  const changes: unknown[] = [];
  store.on("change", (event) => changes.push(event));

  const result = grid.applyRemoteOperations(SET_THEN_REFUSED_MOVE);

  expect(result.status).toBe("rejected");
  expect(store.getCell({ sheet: "s1", row: 5, col: 2 }).resolved).toBeNull();
  expect(changes).toEqual([]);
});
