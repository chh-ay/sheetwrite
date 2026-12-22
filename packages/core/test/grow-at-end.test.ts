import { beforeAll, describe, expect, test } from "bun:test";

import { DocumentController } from "../src/document-controller.js";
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

  test("rows that are no longer the last ones are removed as usual", () => {
    const { store, controller } = make_document();
    const at = cell("b", 0, 0);
    controller.commit(
      [{ op: "set", addr: at, value: { kind: "formula", src: "=SUM(Data!A1:A30)" } }],
      "api",
    );
    controller.commit([{ op: "removeRows", sheet: "a", at: 10, count: 5, atEnd: true }], "api");
    expect(store.getFormula(at)).toBe("=SUM(Data!A1:A25)");
    controller.destroy();
    store.dispose();
  });
});
