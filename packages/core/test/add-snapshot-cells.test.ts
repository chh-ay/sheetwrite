// Circular formulas and those that read one can't be calculated again, so their snapshot cells have
// to carry the results that the file saved. Other formulas carry none.

import { beforeAll, expect, it, type Mock, spyOn } from "bun:test";

import { strToU8, zipSync } from "fflate";

import { addSnapshotCells } from "../src/add-snapshot-cells.js";
import { getEngine } from "../src/engine.js";
import { initSheetwrite, isSheetwriteReady } from "../src/grid.js";
import type { WorkbookSnapshot } from "../src/types.js";
import { XlsxCells } from "../src/xlsx-cells.js";

const NS = "http://schemas.openxmlformats.org";
const OFFICE = `${NS}/officeDocument/2006/relationships`;

/** An `.xlsx` file with one sheet, whose first row has `cells`. */
function file(cells: string, later_rows = ""): Uint8Array {
  const type = "application/vnd.openxmlformats-officedocument.spreadsheetml";
  const parts = {
    "[Content_Types].xml": `<Types xmlns="${NS}/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="${type}.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="${type}.worksheet+xml"/></Types>`,
    "_rels/.rels": `<Relationships xmlns="${NS}/package/2006/relationships"><Relationship Id="rId1" Type="${OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
    "xl/workbook.xml": `<workbook xmlns="${NS}/spreadsheetml/2006/main" xmlns:r="${OFFICE}"><sheets><sheet name="Loop" sheetId="1" r:id="rId1"/></sheets></workbook>`,
    "xl/_rels/workbook.xml.rels": `<Relationships xmlns="${NS}/package/2006/relationships"><Relationship Id="rId1" Type="${OFFICE}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>`,
    "xl/worksheets/sheet1.xml": `<worksheet xmlns="${NS}/spreadsheetml/2006/main"><sheetData><row r="1">${cells}</row>${later_rows}</sheetData></worksheet>`,
  };
  return zipSync(
    Object.fromEntries(Object.entries(parts).map(([name, text]) => [name, strToU8(text)])),
  );
}

beforeAll(async () => {
  await initSheetwrite();
});

it("saves the results of circular formulas and of those that read one", async () => {
  const bytes = file(
    '<c r="A1"><f>A1+1</f><v>7</v></c>' +
      '<c r="B1"><f>A1*2</f><v>14</v></c>' +
      '<c r="C1" t="e"><f>1/(A1-A1)</f><v>#DIV/0!</v></c>' +
      '<c r="D1"><f>1+2</f><v>99</v></c>' +
      '<c r="E1"><v>5</v></c>',
  );
  const cells = await XlsxCells.read(bytes, 1_000, bytes.length);
  const columns = ["a", "b", "c", "d", "e"].map((key) => ({
    key,
    header: key,
    width: 100,
    type: "general" as const,
  }));
  const snapshot: WorkbookSnapshot = {
    schemaVersion: 1,
    workbook: { activeSheet: "loop" },
    sheets: [{ id: "loop", name: "Loop", order: 0, rowCount: 1, columns, cells: [] }],
  };
  await addSnapshotCells(snapshot, {
    cells,
    sheets: ["loop"],
    styles: [undefined],
    onProblem: (problem) => {
      throw new Error(`${problem.kind} ${problem.name}`);
    },
  });

  const found = snapshot.sheets[0]?.cells.flatMap((block) =>
    block.cells.map((cell) => [block.startCol + cell.colOffset, cell.value.kind, cell.saved]),
  );
  expect(found).toEqual([
    [0, "formula", { kind: "literal", value: 7 }],
    [1, "formula", { kind: "literal", value: 14 }],
    [2, "formula", { kind: "error", error: "#DIV/0!" }],
    [3, "formula", undefined],
    [4, "literal", undefined],
  ]);
});

/** Leaves the engine only so many mebibytes, until the returned function runs. */
function leave_memory(mebibytes: number): () => void {
  const buffer = { byteLength: 2 ** 32 - mebibytes * 1024 * 1024 } as ArrayBuffer;
  const memory = spyOn(getEngine(), "getMemory").mockReturnValue({ buffer } as WebAssembly.Memory);
  const room = spyOn(getEngine(), "hasRoomFor").mockReturnValue(false);
  return () => {
    room.mockRestore();
    memory.mockRestore();
  };
}

it("reads a file that could take all memory only after the engine has room for it", async () => {
  const bytes = file('<c r="A1"><v>5</v></c><c r="B1"><f>A1+1</f><v>6</v></c>');
  const could_take_all = 2 ** 32;

  const cells = await XlsxCells.read(bytes, 1_000, could_take_all);
  expect(cells.sheetNames()).toEqual(["Loop"]);
  cells.dispose();

  const restore = leave_memory(0);
  try {
    await expect(XlsxCells.read(bytes, 1_000, could_take_all)).rejects.toMatchObject({
      code: "resource-limit",
    });
  } finally {
    restore();
  }
});

it("needs no memory for the empty cells between two far ones", async () => {
  const bytes = file(
    '<c r="A1"><v>1</v></c>',
    '<row r="1000000"><c r="E1000000"><v>2</v></c></row>',
  );
  // Dense cells for all 5 million places would take 78 MiB, and the check wants twice that.
  const restore = leave_memory(50);
  try {
    const cells = await XlsxCells.read(bytes, 1_000, 2 ** 32);
    cells.dispose();
  } finally {
    restore();
  }
});

it("refuses a file that is too large even for an engine of its own", async () => {
  const bytes = file('<c r="A1"><v>5</v></c>');
  const xlsximport_new = () => {
    throw new WebAssembly.RuntimeError("unreachable");
  };
  const { Instance } = WebAssembly;
  const start = spyOn(WebAssembly, "Instance") as unknown as Mock<
    (module: WebAssembly.Module, imports: WebAssembly.Imports) => WebAssembly.Instance
  >;
  start.mockImplementation((module, imports) => {
    const { exports } = new Instance(module, imports);
    return { exports: { ...exports, xlsximport_new } };
  });
  try {
    await expect(XlsxCells.read(bytes, 1_000, 2 ** 32)).rejects.toMatchObject({
      code: "resource-limit",
    });
    expect(isSheetwriteReady()).toBe(true);
  } finally {
    start.mockRestore();
  }
});

it("stops the engine when it traps while an XLSX file is read", async () => {
  const bytes = file('<c r="A1"><v>5</v></c>');
  const cells = await XlsxCells.read(bytes, 1_000, bytes.length);
  const { prototype } = getEngine().XlsxImport;
  const sheet_names = spyOn(prototype, "sheetNames").mockImplementation(() => {
    throw new WebAssembly.RuntimeError("unreachable");
  });
  // After a real trap the file stays borrowed.
  const free = spyOn(prototype, "free").mockImplementation(() => {
    throw new Error("attempted to take ownership of Rust value while it was borrowed");
  });
  try {
    expect(() => cells.sheetNames()).toThrow(expect.objectContaining({ code: "engine-failed" }));
    expect(() => cells.dispose()).not.toThrow();
    expect(isSheetwriteReady()).toBe(false);
  } finally {
    sheet_names.mockRestore();
    free.mockRestore();
    await initSheetwrite();
  }
});
