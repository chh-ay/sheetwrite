import { afterEach, beforeAll, beforeEach, expect, it } from "bun:test";

import {
  createGrid,
  fromXlsxWorkbook,
  fromXlsxWorkbookFile,
  type Grid,
  initSheetwrite,
  type XlsxWorkbookOptions,
} from "@sheetwrite/core";
import { installCanvasTestStubs } from "@sheetwrite/core/testing";

import { xlsxAddon } from "../src/index.js";
import { rawXlsx, worksheet } from "./raw-opc.js";

const CENTRAL_SIGNATURE = 0x02014b50;
const LOCAL_SIGNATURE = 0x04034b50;

/** 200 rows of two numbers: small XML, a snapshot about twice its size. */
const NUMBER_ROWS = Array.from(
  { length: 200 },
  (_, row) =>
    `<row r="${row + 1}"><c r="A${row + 1}"><v>${row}</v></c><c r="B${row + 1}"><v>${row}</v></c></row>`,
).join("");

function numbers_xlsx(workbook_extra?: string): Uint8Array {
  return rawXlsx({
    ...(workbook_extra ? { workbookExtra: workbook_extra } : {}),
    sheets: [{ xml: worksheet(`<sheetData>${NUMBER_ROWS}</sheetData>`) }],
  });
}

/** The same package with the declared size of `part` one byte larger in both ZIP headers. */
function with_wrong_size(bytes: Uint8Array, part: string): Uint8Array {
  const copy = bytes.slice();
  const view = new DataView(copy.buffer);
  const name = new TextEncoder().encode(part);
  const named_at = (offset: number) => name.every((byte, index) => copy[offset + index] === byte);
  for (let offset = 0; offset + 46 < copy.length; offset++) {
    const signature = view.getUint32(offset, true);
    if (signature === LOCAL_SIGNATURE && named_at(offset + 30)) {
      view.setUint32(offset + 22, view.getUint32(offset + 22, true) + 1, true);
    } else if (signature === CENTRAL_SIGNATURE && named_at(offset + 46)) {
      view.setUint32(offset + 24, view.getUint32(offset + 24, true) + 1, true);
    }
  }
  return copy;
}

/** Malformed workbooks, each with the options to read it and the refusal it must give. */
const MALFORMED: readonly [string, Uint8Array, XlsxWorkbookOptions, RegExp][] = [
  [
    "a worksheet whose declared size is wrong",
    with_wrong_size(numbers_xlsx(), "xl/worksheets/sheet1.xml"),
    {},
    /does not have its declared size in xl\/worksheets\/sheet1\.xml/,
  ],
  [
    "a snapshot larger than the import size limit",
    numbers_xlsx(),
    { resourceLimits: { maxTotalUncompressedBytes: 16_000 } },
    /imported invalid workbook snapshot: Snapshot maxSerializedBytes limit 16000 exceeded/,
  ],
  [
    "an invalid cell reference",
    rawXlsx({
      sheets: [
        { xml: worksheet('<sheetData><row r="1"><c r="A0"><v>1</v></c></row></sheetData>') },
      ],
    }),
    {},
    /impossible address in xl\/worksheets\/sheet1\.xml/,
  ],
  [
    "two defined names that differ only in case",
    // Constants, so the names differ only in case: no sheet they read is missing.
    numbers_xlsx(
      '<definedNames><definedName name="total">1</definedName><definedName name="TOTAL">2</definedName></definedNames>',
    ),
    {},
    /imported invalid workbook snapshot: Named range names must be unique within their scope/,
  ],
];

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

it.each(MALFORMED)("fromXlsxWorkbook refuses %s", async (_name, bytes, options, refusal) => {
  await expect(fromXlsxWorkbook(bytes, options)).rejects.toThrow(refusal);
});

let grid: Grid;
let host: HTMLDivElement;
let restore_canvas: () => void;
beforeEach(() => {
  restore_canvas = installCanvasTestStubs();
  host = document.createElement("div");
  document.body.append(host);
  grid = createGrid(host, {
    workbook: {
      activeSheet: "s1",
      sheets: [
        {
          id: "s1",
          name: "Kept",
          rowCount: 1,
          columns: [{ key: "a", header: "A", width: 80, type: "text" }],
        },
      ],
    },
    data: { rowCount: 1, columns: { a: ["kept"] } },
  });
});
afterEach(() => {
  grid.destroy();
  host.remove();
  restore_canvas();
});

it.each(MALFORMED)(
  "a grid's workbook import refuses %s and keeps its document",
  async (_name, bytes, options, refusal) => {
    const file = new Blob([new Uint8Array(bytes)]);
    await expect(
      grid.importWorkbook((signal) => fromXlsxWorkbookFile(file, { ...options, signal })),
    ).rejects.toThrow(refusal);
    expect(grid.store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("kept");
  },
);
