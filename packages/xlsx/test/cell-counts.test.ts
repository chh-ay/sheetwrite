// Every way into a workbook has to keep every cell, also at the sizes where the reader starts a
// new block and the store a new page.

import { afterAll, beforeAll, describe, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  fromXlsxWorkbook,
  fromXlsxWorkbookFile,
  initSheetwrite,
  SheetwriteStore,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { installCanvasTestStubs } from "@sheetwrite/core/testing";

import { xlsxAddon } from "../src/index.js";
import { openFile } from "./open-file.js";
import { EXCEL_METADATA_PARTS, rawXlsx, worksheet } from "./raw-opc.js";
import { book, sheet } from "./workbook-fixtures.js";

const LAST_ROW = 1_048_576;

let restore: () => void;

beforeAll(async () => {
  restore = installCanvasTestStubs();
  await initSheetwrite({ addons: [xlsxAddon()] });
});
afterAll(() => restore());

/** `[row, column]`, both from 1, in the order of a file. */
type Place = readonly [number, number];

function column_name(column: number): string {
  const letter = String.fromCharCode(65 + ((column - 1) % 26));
  return column > 26 ? column_name(Math.floor((column - 1) / 26)) + letter : letter;
}

function value_at([row, column]: Place): number {
  return row * 100 + column;
}

function file_with(places: readonly Place[]): Uint8Array {
  const rows = new Map<number, string[]>();
  for (const place of places) {
    const [row, column] = place;
    const cells = rows.get(row) ?? [];
    if (cells.length === 0) rows.set(row, cells);
    cells.push(`<c r="${column_name(column)}${row}"><v>${value_at(place)}</v></c>`);
  }

  const xml = Array.from(rows, ([row, cells]) => `<row r="${row}">${cells.join("")}</row>`);
  return rawXlsx({ sheets: [{ xml: worksheet(`<sheetData>${xml.join("")}</sheetData>`) }] });
}

function grid_places(rows: number, columns: number, keeps = (_: Place) => true): Place[] {
  const all = Array.from({ length: rows * columns }, (_, index): Place => {
    return [Math.floor(index / columns) + 1, (index % columns) + 1];
  });
  return all.filter(keeps);
}

/** How many of `places` have their value, and how many cells there are in all. */
function count(snapshot: WorkbookSnapshot, places: readonly Place[]) {
  const values = new Map<string, unknown>();
  for (const block of snapshot.sheets[0]?.cells ?? []) {
    for (const { rowOffset: row, colOffset: column, value } of block.cells) {
      const at = `${block.startRow + row + 1}:${block.startCol + column + 1}`;
      if (value.kind === "literal") values.set(at, value.value);
    }
  }

  const right = places.filter((place) => values.get(place.join(":")) === value_at(place));
  return { right: right.length, all: values.size };
}

const WAYS_IN: Record<string, (file: Blob) => Promise<WorkbookSnapshot>> = {
  fromXlsxWorkbook: async (file) => fromXlsxWorkbook(await file.arrayBuffer()),
  fromXlsxWorkbookFile: (file) => fromXlsxWorkbookFile(file),
  "File > Open": async (file) => {
    const start = book([sheet("before", "Before")]);
    const host = document.createElement("div");
    document.body.append(host);
    const grid = createGridFromSnapshot(host, start);
    try {
      await openFile(grid, host, new File([file], "book.xlsx"));
      return grid.exportSnapshot();
    } finally {
      grid.destroy();
      host.remove();
    }
  },
};

const EDGES = [15, 16, 17, 47, 48, 49, 1_023, 1_024, 1_025, 4_095, 4_096, 4_097];
const SHAPES: Record<string, readonly Place[]> = {
  ...Object.fromEntries(EDGES.map((rows) => [`${rows} full rows`, grid_places(rows, 17)])),
  "every second cell": grid_places(4_097, 33, ([row, column]) => (row + column) % 2 === 0),
  "one cell every 500 rows": Array.from({ length: 2_000 }, (_, index) => [index * 500 + 1, 1]),
  "one cell in the last row": [[LAST_ROW, 1]],
  "one cell in the last column": [[1, 16_384]],
  "a wide row, then one cell far down": [...grid_places(1, 16_384), [1_200, 1]],
};

describe.each(Object.keys(WAYS_IN))("%s", (way) => {
  it.each(Object.keys(SHAPES))("keeps %s", async (shape) => {
    const places = SHAPES[shape] ?? [];
    const snapshot = await WAYS_IN[way]!(new Blob([new Uint8Array(file_with(places))]));

    expect(count(snapshot, places)).toEqual({ right: places.length, all: places.length });
  });
});

describe("empty cells don't count toward the size limit", () => {
  const SHEETS = 60;
  const two_cells: Place[] = [
    [1, 1],
    [200_000, 20],
  ];
  const cell = ([row, column]: Place) =>
    `<row r="${row}"><c r="${column_name(column)}${row}"><v>1</v></c></row>`;
  const file_of = (count: number, places: readonly Place[]) => {
    const xml = worksheet(`<sheetData>${places.map(cell).join("")}</sheetData>`);
    return rawXlsx({ sheets: Array.from({ length: count }, () => ({ xml })) });
  };

  it.each(Object.keys(WAYS_IN))("many large sheets open with %s", async (way) => {
    const file = new Blob([new Uint8Array(file_of(SHEETS, two_cells))]);
    const { sheets } = await WAYS_IN[way]!(file);

    expect(sheets).toHaveLength(SHEETS);
    for (const { rowCount: row_count, cells } of sheets) {
      expect(row_count).toBe(200_000);
      expect(cells.flatMap((block) => block.cells)).toHaveLength(two_cells.length);
    }
  });

  it("the store counts the cells of the file", async () => {
    const open = async (max: number) => {
      const snapshot = await fromXlsxWorkbook(file_of(SHEETS, two_cells));
      const limits = { snapshotResourceLimits: { maxFilledCells: max } };
      SheetwriteStore.fromSnapshot(snapshot, limits).dispose();
    };

    await open(2 * SHEETS);
    await expect(open(2 * SHEETS - 1)).rejects.toThrow("at most 119 fit");
  });

  it("a sheet with a cell in the last row and column is refused, with the rows that fit", async () => {
    const file = file_of(1, [[LAST_ROW, 16_384]]);
    await expect(fromXlsxWorkbook(file)).rejects.toMatchObject({
      code: "xlsx-resource-limit",
      resource: "maxRowsPerSheet",
      limit: 262_143,
    });
  });
});

describe("a spill that ends below and right of the data", () => {
  const spill = (cell: string, formula: string) =>
    `<c r="${cell}" cm="1"><f t="array" ref="${cell}">${formula}</f><v>1</v></c>`;
  // VSTACK is in a module that loads on demand.
  const stacked = spill("A1", "_xlfn.VSTACK(_xlfn.SEQUENCE(3),9)");
  const row = `${stacked}${spill("C1", "_xlfn.SEQUENCE(1,3)")}`;
  const file = rawXlsx({
    ...EXCEL_METADATA_PARTS,
    sheets: [{ xml: worksheet(`<sheetData><row r="1">${row}</row></sheetData>`) }],
  });

  it.each(Object.keys(WAYS_IN))("has its room with %s", async (way) => {
    const snapshot = await WAYS_IN[way]!(new Blob([new Uint8Array(file)]));
    const { id, rowCount: row_count, columns } = snapshot.sheets[0]!;
    expect([row_count, columns.length]).toEqual([4, 5]);

    const store = SheetwriteStore.fromSnapshot(snapshot);
    const shown = (row: number, col: number) => store.getCell({ sheet: id, row, col }).resolved;
    expect([shown(0, 0), shown(3, 0), shown(0, 4)]).toEqual([1, 9, 3]);
    store.dispose();
  });
});

describe("saved results of formulas", () => {
  it("stay out unless the formula is circular or reads one that is", async () => {
    const cells =
      '<c r="A1"><f ca="1">B1+1</f><v>7</v></c><c r="B1"><f ca="1">A1+C1</f><v>6</v></c>';
    const data = `<row r="1">${cells}</row><row r="2"><c r="A2"><f>C2+1</f><v>1</v></c><c r="B2"><f ca="1">A1*2</f><v>14</v></c></row>`;
    const file = rawXlsx({ sheets: [{ xml: worksheet(`<sheetData>${data}</sheetData>`) }] });
    const { sheets } = await fromXlsxWorkbook(file);

    const found = sheets[0]!.cells.flatMap((block) => block.cells);
    expect(found.map(({ saved }) => saved)).toEqual([
      { kind: "literal", value: 7 },
      { kind: "literal", value: 6 },
      undefined,
      { kind: "literal", value: 14 },
    ]);
  });
});
