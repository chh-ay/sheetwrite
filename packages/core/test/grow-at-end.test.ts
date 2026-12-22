import { beforeAll, describe, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
import { validateDocumentOperationShape } from "../src/document-protocol.js";
import { initSheetwrite, SheetwriteStore } from "../src/index.js";
import { rebaseDocumentOperations } from "../src/rebase.js";
import type { DocumentOp } from "../src/types/document.js";

const ROWS = 30;
const COLUMNS = 3;

const column = (key: string) => ({ key, header: key, width: 80, type: "number" as const });

function make_document() {
  const sheet = (id: string, name: string) => ({
    id,
    name,
    rowCount: ROWS,
    columns: Array.from({ length: COLUMNS }, (_, index) => column(`${id}${index}`)),
  });
  const store = new SheetwriteStore({
    activeSheet: "a",
    sheets: [sheet("a", "Data"), sheet("b", "Other")],
  });
  const controller = new DocumentController({
    store,
    loadable: store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: () => {},
    onHistoryApplied: () => {},
  });
  return { store, controller };
}

const cell = (sheet: string, row: number, col: number) => ({ sheet, row, col });

describe("growing a sheet at its end", () => {
  beforeAll(async () => {
    await initSheetwrite();
  });

  const grown: [string, DocumentOp][] = [
    ["rows", { op: "addRows", sheet: "a", at: ROWS, count: 10, atEnd: true }],
    [
      "columns",
      {
        op: "addColumns",
        sheet: "a",
        at: COLUMNS,
        columns: [column("x"), column("y")],
        atEnd: true,
      },
    ],
  ];

  test.each(grown)("%s: no formula or rule changes, nor by undo and redo", (_name, grow) => {
    const { store, controller } = make_document();
    const formulas = ["=COUNTBLANK(Data!A1:H100)", "=Data!A50", "=Data!H1", "=ROWS(Data!A1:A100)"];
    controller.commit(
      [
        ...formulas.map((src, row): DocumentOp => ({
          op: "set",
          addr: cell("b", row, 0),
          value: { kind: "formula", src },
        })),
        {
          op: "setValidationRule",
          sheet: "a",
          rule: {
            id: "v",
            range: { sheet: "a", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
            condition: { kind: "custom", formula: "=SUM($A$1:$H$100)>0" },
            policy: "reject",
          },
        },
      ],
      "api",
    );
    const read = () => ({
      formulas: formulas.map((_, row) => store.getFormula(cell("b", row, 0))),
      rows: store.getCell(cell("b", 3, 0)).resolved,
      rules: store.getWorkbook().sheets[0]?.validationRules,
    });
    const before = read();
    expect(before.formulas).toEqual(formulas);
    const size = () => {
      const sheet = store.getWorkbook().sheets[0];
      return [sheet?.rowCount, sheet?.columns.length];
    };
    const [start, end] = [size(), grow.op === "addRows" ? [40, 3] : [30, 5]];

    expect(controller.commit([grow], "api").status).toBe("applied");
    expect(size()).toEqual(end);
    expect(read()).toEqual(before);
    controller.undo();
    expect(size()).toEqual(start);
    expect(read()).toEqual(before);
    controller.redo();
    expect(size()).toEqual(end);
    expect(read()).toEqual(before);
    controller.destroy();
    store.dispose();
  });

  test("undoing the deletion of the last rows still moves references back", () => {
    const { store, controller } = make_document();
    const at = cell("b", 0, 0);
    controller.commit(
      [{ op: "set", addr: at, value: { kind: "formula", src: "=ROWS(Data!A1:A100)" } }],
      "api",
    );
    controller.commit([{ op: "removeRows", sheet: "a", at: 20, count: 10 }], "api");
    expect(store.getFormula(at)).toBe("=ROWS(Data!A1:A90)");
    controller.undo();
    expect(store.getFormula(at)).toBe("=ROWS(Data!A1:A100)");
    controller.destroy();
    store.dispose();
  });

  test("a peer that grows the sheet doesn't conflict with a formula on its way", () => {
    const formula: DocumentOp = {
      op: "set",
      addr: cell("a", 2, 0),
      value: { kind: "formula", src: "=SUM(B1:B100)" },
    };
    const grow: DocumentOp = { op: "addRows", sheet: "a", at: ROWS, count: 10 };

    expect(rebaseDocumentOperations([formula], [{ ...grow, atEnd: true }])).toEqual({
      status: "rebased",
      operations: [formula],
    });
    expect(rebaseDocumentOperations([formula], [grow]).status).toBe("conflict");
  });

  const write = (sheet: string, row: number, value: number): DocumentOp => ({
    op: "set",
    addr: cell(sheet, row, 0),
    value: { kind: "literal", value },
  });
  const sum: DocumentOp = {
    op: "set",
    addr: cell("b", 0, 0),
    value: { kind: "formula", src: "=SUM(Data!A1:A100)" },
  };
  const grow = (at: number): DocumentOp => ({
    op: "addRows",
    sheet: "a",
    at,
    count: 10,
    atEnd: true,
  });

  test("undo takes the last rows, also after a peer grew the sheet", () => {
    const { store, controller } = make_document();
    const row_count = () => store.getWorkbook().sheets[0]?.rowCount;
    controller.commit([sum, write("a", ROWS - 1, 1)], "api");
    controller.commit([grow(ROWS)], "api");
    controller.applyRemoteOperations([grow(ROWS + 10), write("a", 32, 32)]);

    expect(controller.undo()?.status).toBe("applied");
    expect(row_count()).toBe(ROWS + 10);
    expect(store.getFormula(cell("b", 0, 0))).toBe("=SUM(Data!A1:A100)");
    expect(store.getCell(cell("a", 32, 0)).resolved).toBe(32);

    expect(controller.redo()?.status).toBe("applied");
    expect(row_count()).toBe(ROWS + 20);
    expect(store.getFormula(cell("b", 0, 0))).toBe("=SUM(Data!A1:A100)");
    controller.destroy();
    store.dispose();
  });

  test("undo keeps every value after a peer inserted a row above", () => {
    const { store, controller } = make_document();
    controller.commit([write("a", ROWS - 2, 28), write("a", ROWS - 1, 29)], "api");
    controller.commit([grow(ROWS)], "api");
    controller.applyRemoteOperations([{ op: "addRows", sheet: "a", at: 0, count: 1 }]);

    expect(controller.undo()?.status).toBe("applied");
    expect(store.getWorkbook().sheets[0]?.rowCount).toBe(ROWS + 1);
    expect([ROWS - 1, ROWS].map((row) => store.getCell(cell("a", row, 0)).resolved)).toEqual([
      28, 29,
    ]);
    controller.destroy();
    store.dispose();
  });

  test("undo is refused while a peer's value is in the last rows", () => {
    const { store, controller } = make_document();
    controller.commit([grow(ROWS)], "api");
    controller.applyRemoteOperations([write("a", ROWS + 9, 7)]);

    expect(controller.undo()?.status).toBe("rejected");
    expect(store.getWorkbook().sheets[0]?.rowCount).toBe(ROWS + 10);
    expect(store.getCell(cell("a", ROWS + 9, 0)).resolved).toBe(7);

    controller.applyRemoteOperations([
      {
        op: "clearRange",
        range: { sheet: "a", start: { row: 39, col: 0 }, end: { row: 39, col: 0 } },
      },
    ]);
    expect(controller.undo()?.status).toBe("applied");
    expect(store.getWorkbook().sheets[0]?.rowCount).toBe(ROWS);
    controller.destroy();
    store.dispose();
  });

  test("undo of a paste past the end takes the pasted rows away", () => {
    const { store, controller } = make_document();
    controller.commit([grow(ROWS), write("a", ROWS + 9, 7)], "api");

    expect(controller.undo()?.status).toBe("applied");
    expect(store.getWorkbook().sheets[0]?.rowCount).toBe(ROWS);
    expect(controller.redo()?.status).toBe("applied");
    expect(store.getCell(cell("a", ROWS + 9, 0)).resolved).toBe(7);
    controller.destroy();
    store.dispose();
  });

  const shrunk: [string, DocumentOp][] = [
    ["rows", { op: "removeRows", sheet: "a", at: ROWS - 5, count: 5, atEnd: true }],
    ["columns", { op: "removeColumns", sheet: "a", at: COLUMNS - 1, count: 1, atEnd: true }],
  ];

  test.each(shrunk)(
    "%s: taking the last ones and undoing it changes no formula",
    (_name, shrink) => {
      const { store, controller } = make_document();
      controller.commit([sum], "api");
      const size = () => {
        const sheet = store.getWorkbook().sheets[0];
        return [sheet?.rowCount, sheet?.columns.length];
      };

      expect(controller.commit([shrink], "api").status).toBe("applied");
      expect(size()).toEqual(
        shrink.op === "removeRows" ? [ROWS - 5, COLUMNS] : [ROWS, COLUMNS - 1],
      );
      expect(store.getFormula(cell("b", 0, 0))).toBe("=SUM(Data!A1:A100)");
      expect(controller.undo()?.status).toBe("applied");
      expect(size()).toEqual([ROWS, COLUMNS]);
      expect(store.getFormula(cell("b", 0, 0))).toBe("=SUM(Data!A1:A100)");
      controller.destroy();
      store.dispose();
    },
  );

  test("`atEnd` is refused anywhere but at the end, and over data", () => {
    const { store, controller } = make_document();
    controller.commit([write("a", ROWS - 1, 1)], "api");
    const refused: DocumentOp[] = [
      { op: "addRows", sheet: "a", at: 5, count: 1, atEnd: true },
      { op: "removeRows", sheet: "a", at: 10, count: 5, atEnd: true },
      { op: "removeRows", sheet: "a", at: ROWS - 5, count: 5, atEnd: true },
      { op: "addColumns", sheet: "a", at: 0, columns: [column("x")], atEnd: true },
      { op: "removeColumns", sheet: "a", at: 0, count: 1, atEnd: true },
    ];

    expect(refused.map((operation) => controller.commit([operation], "api").status)).toEqual(
      refused.map(() => "rejected"),
    );
    expect(store.getCell(cell("a", ROWS - 1, 0)).resolved).toBe(1);
    controller.destroy();
    store.dispose();
  });

  test("a value of `atEnd` that isn't a boolean is invalid", () => {
    expect(validateDocumentOperationShape(grow(ROWS), "operation")).toEqual([]);
    expect(validateDocumentOperationShape({ ...grow(ROWS), atEnd: "no" }, "operation")).not.toEqual(
      [],
    );
  });
});
