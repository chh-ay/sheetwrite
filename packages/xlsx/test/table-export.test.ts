import { beforeAll, describe, expect, it } from "bun:test";

import type { Workbook } from "@sheetwrite/core";
import {
  createGrid,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxTable,
  toXlsxTableStream,
} from "@sheetwrite/core";

import { installCanvasTestStubs } from "../../core/src/testing.js";
import { buildXlsxModel, xlsxAddon } from "../src/index.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

function workbook(): Workbook {
  return {
    activeSheet: "s",
    sheets: [
      {
        id: "s",
        name: "S",
        rowCount: 3,
        columns: [
          { key: "a", header: "A", width: 80 },
          { key: "b", header: "B", width: 75 },
        ],
      },
    ],
  };
}

describe("table XLSX export", () => {
  it("writes no file while the engine has stopped and the cells aren't back", async () => {
    const restore = installCanvasTestStubs();
    const grid = await createGrid(document.body.appendChild(document.createElement("div")), {
      workbook: workbook(),
    });
    grid.on("engine-failed", (event) => event.preventDefault());
    const { store } = grid;
    const addr = { sheet: "s", row: 0, col: 0 };
    const edit = { op: "set", addr, value: { kind: "literal", value: "x" } } as const;
    Object.defineProperty(Reflect.get(store, "data_engine"), "applyPatches", {
      configurable: true,
      value: () => {
        throw new WebAssembly.RuntimeError("unreachable");
      },
    });
    expect(() => store.applyTransaction({ patches: [edit] })).toThrow();

    const refused = { code: "incomplete-data" };
    await expect(toXlsxTable(store.getWorkbook(), store)).rejects.toMatchObject(refused);
    const reader = toXlsxTableStream(store.getWorkbook(), store).getReader();
    await expect(reader.read()).rejects.toMatchObject(refused);

    grid.destroy();
    restore();
    await initSheetwrite();
  });

  it("carries styles, formats, dimensions, merges, and hidden-column projection", async () => {
    const source = workbook();
    source.sheets[0]!.columns[0]!.headerStyle = { font: { bold: true } };
    source.sheets[0]!.columns[0]!.cellStyle = { font: { color: "#112233", bold: true } };
    source.sheets[0]!.columns[1]!.numberFormat = "#,##0.00";
    source.sheets[0]!.merges = [{ r0: 0, c0: 0, r1: 1, c1: 1 }];
    source.sheets[0]!.rowHeights = new Map([[1, 42]]);
    const store = new SheetwriteStore(source);
    store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s", row: 0, col: 0 },
          value: { kind: "literal", value: "styled" },
          style: {
            font: { size: 13.5, bold: false },
            fill: { solid: "#ff0000" },
            alignment: { wrapText: true },
          },
        },
        {
          op: "set",
          addr: { sheet: "s", row: 2, col: 1 },
          value: { kind: "literal", value: 1234.5 },
        },
      ],
    });
    const model = buildXlsxModel(store.getWorkbook(), store)!;
    expect(model.sheetName).toBe("S");
    expect(model.columnWidths).toEqual([80, 75]);
    expect(model.rows[0]![0]).toMatchObject({ value: "A", style: { font: { bold: true } } });
    expect(model.rows[1]![0]).toMatchObject({
      value: "styled",
      // Its whole format: nothing of its column's is in it.
      style: { font: { size: 13.5 }, fill: { solid: "#ff0000" }, alignment: { wrapText: true } },
      columnSpan: 2,
      rowSpan: 2,
    });
    expect(model.rows[1]![1]).toBeNull();
    expect(model.rows[2]![0]).toBeNull();
    expect(model.rows[2]![1]).toBeNull();
    expect(model.rows[3]![1]).toMatchObject({ value: 1234.5, numberFormat: "#,##0.00" });
    expect(model.rows[3]![0]?.style).toEqual({ font: { color: "#112233", bold: true } });
    expect(model.rowHeights[2]).toBe(42);
    const round_tripped = await fromXlsxWorkbook(await toXlsxTable(store.getWorkbook(), store));
    expect(round_tripped.sheets[0]?.merges).toEqual([{ r0: 1, c0: 0, r1: 2, c1: 1 }]);
    store.dispose();

    const projected = workbook();
    projected.sheets[0]!.columns[0]!.visible = false;
    const projected_store = new SheetwriteStore(projected);
    const projected_model = buildXlsxModel(projected_store.getWorkbook(), projected_store)!;
    expect(projected_model.columnWidths).toEqual([75]);
    expect(projected_model.rows[0]!.map((cell) => cell?.value)).toEqual(["B"]);
    projected_store.dispose();
  });
});
