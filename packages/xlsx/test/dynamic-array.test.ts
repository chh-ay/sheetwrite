import { beforeAll, describe, expect, it } from "bun:test";

import {
  cellA1,
  fromXlsxWorkbook,
  initSheetwrite,
  SheetwriteStore,
  toXlsxWorkbook,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { sheetwriteWorkbookBackend } from "../src/workbook.js";
import {
  EXCEL_METADATA,
  EXCEL_METADATA_PARTS,
  packageProblems,
  rawXlsx,
  TRANSITIONAL_REL,
  worksheet,
} from "./raw-opc.js";
import {
  book,
  cellsOf,
  collectWarnings,
  columns,
  formula,
  partNames,
  partText,
  sheet,
} from "./workbook-fixtures.js";

/** A1 spills `=SEQUENCE(3)` down to A3; B1 holds one value. */
const spill_book = () =>
  book([sheet("s1", "Spill", [[formula("=SEQUENCE(3)"), formula("=SUM(1,2)")]], { rowCount: 4 })]);

/** A one-sheet file with Excel's dynamic-array metadata; parts are stored, so repeated XML passes the compression-ratio limit. */
const dynamic_array_file = (sheet_data: string) =>
  rawXlsx({
    sheets: [{ xml: worksheet(`<sheetData>${sheet_data}</sheetData>`) }],
    ...EXCEL_METADATA_PARTS,
    compressionLevel: 0,
  });

/** The non-empty cells of a snapshot's first sheet, by position. */
const filled_cells = (snapshot: Parameters<typeof cellsOf>[0]) =>
  cellsOf(snapshot)
    .filter(({ value }) => value.kind !== "literal" || value.value !== null)
    .map(({ row, col, value }) => ({ row, col, value }));

/** The first rich value a file holds, as `key=value` pairs of its structure; undefined without one. */
function first_rich_value(bytes: Uint8Array): string | undefined {
  if (!partNames(bytes).includes("xl/richData/rdrichvalue.xml")) return undefined;
  const value = /<rv s="(\d+)">(.*?)<\/rv>/u.exec(partText(bytes, "xl/richData/rdrichvalue.xml"));
  const structure = [
    ...partText(bytes, "xl/richData/rdrichvaluestructure.xml").matchAll(/<s [^>]*>(.*?)<\/s>/gu),
  ][Number(value?.[1])]?.[1];
  const keys = [...(structure ?? "").matchAll(/<k n="([^"]+)"/gu)].map((match) => match[1]);
  const values = [...(value?.[2] ?? "").matchAll(/<v>([^<]*)<\/v>/gu)].map((match) => match[1]);
  return keys.map((key, index) => `${key}=${values[index]}`).join(" ");
}

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("dynamic arrays in XLSX", () => {
  it("marks a formula whose result is an array as Excel's dynamic array, and leaves others plain", async () => {
    const bytes = await sheetwriteWorkbookBackend.toXlsxWorkbook(spill_book());
    const xml = partText(bytes, "xl/worksheets/sheet1.xml");

    expect(xml).toContain('<c r="A1" cm="1"><f t="array" ref="A1">_xlfn.SEQUENCE(3)</f></c>');
    expect(xml).toContain('<c r="B1"><f>SUM(1,2)</f></c>');
    expect(partText(bytes, "xl/metadata.xml")).toBe(EXCEL_METADATA);
    expect(partText(bytes, "[Content_Types].xml")).toContain(
      '<Override PartName="/xl/metadata.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"/>',
    );
    expect(partText(bytes, "xl/_rels/workbook.xml.rels")).toContain(
      `Type="${TRANSITIONAL_REL}/sheetMetadata" Target="metadata.xml"`,
    );
    expect(packageProblems(bytes)).toEqual([]);

    const plain = await sheetwriteWorkbookBackend.toXlsxWorkbook(
      book([sheet("s1", "Plain", [[formula("=SUM(1,2)")]])]),
    );
    expect(partText(plain, "xl/worksheets/sheet1.xml")).not.toContain("cm=");
    expect(partNames(plain)).not.toContain("xl/metadata.xml");

    // Excel would intersect A2:A3 in a plain `<f>`, so a formula that reads
    // it as an array is a dynamic array too; an `@` where Excel intersects
    // anyway is left for Excel to show, and any other is `_xlfn.SINGLE`.
    const mixed = await sheetwriteWorkbookBackend.toXlsxWorkbook(
      book([
        sheet(
          "s1",
          "Mixed",
          [[formula("=SUM(A2:A3*B2:B3)"), formula("=@A2:A3"), formula("=SUM(@A2:A3)")]],
          { rowCount: 3 },
        ),
      ]),
    );
    const mixed_xml = partText(mixed, "xl/worksheets/sheet1.xml");
    expect(mixed_xml).toContain('<c r="A1" cm="1"><f t="array" ref="A1">SUM(A2:A3*B2:B3)</f></c>');
    expect(mixed_xml).toContain('<c r="B1"><f>A2:A3</f></c>');
    expect(mixed_xml).toContain('<c r="C1"><f>SUM(_xlfn.SINGLE(A2:A3))</f></c>');
  });

  it("writes a grid's spill with Excel's range and cached values, and reads it back as the same spill", async () => {
    const store = SheetwriteStore.fromSnapshot(spill_book());
    const bytes = await toXlsxWorkbook(store);
    store.dispose();
    const xml = partText(bytes, "xl/worksheets/sheet1.xml");

    expect(xml).toContain(
      '<c r="A1" cm="1"><f t="array" ref="A1:A3">_xlfn.SEQUENCE(3)</f><v>1</v></c>',
    );
    expect(xml).toContain('<c r="A2"><v>2</v></c>');
    expect(xml).toContain('<c r="A3"><v>3</v></c>');

    const imported = await fromXlsxWorkbook(bytes);
    expect(
      cellsOf(imported)
        .filter((cell) => cell.col === 0)
        .map(({ row, value }) => ({ row, value })),
    ).toEqual([{ row: 0, value: formula("=SEQUENCE(3)") }]);
    const restored = SheetwriteStore.fromSnapshot(imported);
    const column = [0, 1, 2].map((row) => restored.getCell({ sheet: "s1", row, col: 0 }).resolved);
    restored.dispose();
    expect(column).toEqual([1, 2, 3]);
  });

  // `below` fills A2; a value there blocks a spill. `rich` is the one rich
  // value Excel 16.0 writes for A1's error: the keys of its `_error`
  // structure, in name order, and their values. Excel calculates always, and
  // stores `ca="1"` on, a circular formula, a volatile one, a blocked spill
  // and a formula that reads one, and `aca="1"` too on an array formula.
  it.each([
    ["a number", "=SUM(1,2)", null, '<c r="A1"><f>SUM(1,2)</f><v>3</v></c>', undefined],
    ["a boolean", "=1=1", null, '<c r="A1" t="b"><f>1=1</f><v>1</v></c>', undefined],
    [
      "text",
      '="a<b"',
      null,
      '<c r="A1" t="str"><f>&quot;a&lt;b&quot;</f><v>a&lt;b</v></c>',
      undefined,
    ],
    ["an error", "=1/0", null, '<c r="A1" t="e"><f>1/0</f><v>#DIV/0!</v></c>', undefined],
    [
      "a circular reference, as Excel's 0",
      "=A1+1",
      null,
      '<c r="A1"><f ca="1">A1+1</f><v>0</v></c>',
      undefined,
    ],
    [
      "a volatile formula",
      "=ROWS(OFFSET(A2,0,0))",
      null,
      '<c r="A1"><f ca="1">ROWS(OFFSET(A2,0,0))</f><v>1</v></c>',
      undefined,
    ],
    [
      "a reader of a volatile formula",
      "=A2*0",
      formula("=RAND()"),
      '<c r="A1"><f ca="1">A2*0</f><v>0</v></c>',
      undefined,
    ],
    [
      "a volatile dynamic array",
      "=SEQUENCE(RANDBETWEEN(1,1))",
      null,
      '<c r="A1" cm="1"><f t="array" aca="1" ref="A1" ca="1">_xlfn.SEQUENCE(RANDBETWEEN(1,1))</f><v>1</v></c>',
      undefined,
    ],
    [
      "a blocked spill's error, with the size it would cover",
      "=SEQUENCE(2)",
      9,
      '<c r="A1" t="e" cm="1" vm="1"><f t="array" aca="1" ref="A1" ca="1">_xlfn.SEQUENCE(2)</f><v>#VALUE!</v></c>',
      "colOffset=0 errorType=8 rwOffset=1 subType=1",
    ],
    [
      "a spill past the sheet's edge, with no size",
      "=SEQUENCE(3)",
      null,
      '<c r="A1" t="e" cm="1" vm="1"><f t="array" aca="1" ref="A1" ca="1">_xlfn.SEQUENCE(3)</f><v>#VALUE!</v></c>',
      "colOffset=0 errorType=8 rwOffset=0 subType=3",
    ],
    [
      "a reader of a blocked spill",
      "=A2",
      formula("=SEQUENCE(3)"),
      '<c r="A1" t="e" vm="1"><f ca="1">A2</f><v>#VALUE!</v></c>',
      "errorType=8 propagated=1",
    ],
    [
      "an empty array's #CALC!",
      "=FILTER({1;2},{1;2}>5)",
      null,
      '<c r="A1" t="e" cm="1" vm="1"><f t="array" ref="A1">_xlfn._xlws.FILTER({1;2},{1;2}&gt;5)</f><v>#VALUE!</v></c>',
      "errorType=13 subType=3",
    ],
    [
      "an uncalled LAMBDA's #CALC!",
      "=LAMBDA(x,x)",
      null,
      '<c r="A1" t="e" vm="1"><f>_xlfn.LAMBDA(_xlpm.x,_xlpm.x)</f><v>#VALUE!</v></c>',
      "errorType=13 subType=24",
    ],
    [
      "a #CALC! passed on from another cell",
      "=A2",
      formula("=LAMBDA(x,x)"),
      '<c r="A1" t="e" vm="1"><f>A2</f><v>#VALUE!</v></c>',
      "errorType=13 propagated=1",
    ],
  ])(
    "caches a formula's value as Excel writes it: %s",
    async (_case, source, below, expected, rich) => {
      const snapshot = book([sheet("s1", "Values", [[formula(source)], [below]], { rowCount: 2 })]);
      const store = SheetwriteStore.fromSnapshot(snapshot);
      const bytes = await toXlsxWorkbook(store);
      store.dispose();

      expect(partText(bytes, "xl/worksheets/sheet1.xml")).toContain(expected);
      expect(first_rich_value(bytes)).toBe(rich);
      expect(packageProblems(bytes)).toEqual([]);
    },
  );

  it("reads Excel's dynamic arrays as spills, array formulas with their area, legacy formulas with Excel's @, and data tables as their saved values", async () => {
    const bytes = rawXlsx({
      sheets: [
        {
          xml: worksheet(
            '<sheetData><row r="1"><c r="A1" cm="1"><f t="array" ref="A1:A3">_xlfn.SEQUENCE(3)</f><v>1</v></c><c r="C1"><f t="array" ref="C1:C2">ROW(A1:A2)</f><v>1</v></c>' +
              '<c r="E1"><f>A1:A3</f><v>1</v></c><c r="F1"><f>SUM(_xlfn.SINGLE(A1:A3))</f><v>1</v></c><c r="G1"><f t="dataTable" ref="G1:G2" dt2D="0" dtr="0" r1="A1"/><v>7</v></c></row>' +
              '<row r="2"><c r="A2"><v>2</v></c><c r="C2"><v>2</v></c><c r="G2"><v>8</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>',
          ),
        },
      ],
      ...EXCEL_METADATA_PARTS,
    });
    const { warnings, onWarning: on_warning } = collectWarnings();

    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes, {
      onWarning: on_warning,
    });

    // The covered cells A2:A3 and C2 keep no value: the formulas fill them again.
    expect(filled_cells(imported)).toEqual([
      { row: 0, col: 0, value: formula("=SEQUENCE(3)") },
      {
        row: 0,
        col: 2,
        value: { kind: "formula", src: "=ROW(A1:A2)", array: { rows: 2, cols: 1 } },
      },
      { row: 0, col: 4, value: formula("=@A1:A3") },
      { row: 0, col: 5, value: formula("=SUM(@A1:A3)") },
      { row: 0, col: 6, value: { kind: "literal", value: 7 } },
      { row: 1, col: 6, value: { kind: "literal", value: 8 } },
    ]);
    expect(warnings.map((warning) => [warning.cell, warning.message])).toEqual([
      ["G1", "Excel data table was kept as the values it saved, which do not recalculate"],
    ]);
  });

  it("fills exactly the area of a formula entered with Ctrl+Shift+Enter, and writes it back so", async () => {
    // C1:C5 is longer than the result, D1:D2 shorter, and E1 holds its first value.
    const arrays =
      '<c r="C1"><f t="array" ref="C1:C5">A1:A3*2</f><v>2</v></c>' +
      '<c r="D1"><f t="array" ref="D1:D2">A1:A3*3</f><v>3</v></c>' +
      '<c r="E1"><f t="array" ref="E1">TRANSPOSE(A1:A3)</f><v>1</v></c>';
    const file = rawXlsx({
      sheets: [
        {
          xml: worksheet(
            `<sheetData><row r="1"><c r="A1"><v>1</v></c>${arrays}</row>` +
              '<row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>',
          ),
        },
      ],
    });

    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(file);
    const store = SheetwriteStore.fromSnapshot(imported);
    const shown = (col: number) =>
      [0, 1, 2, 3, 4].map(
        (row) => store.getCell({ sheet: imported.sheets[0]!.id, row, col }).resolved,
      );
    expect(shown(2)).toEqual([2, 4, 6, "#N/A", "#N/A"]);
    expect(shown(3)).toEqual([3, 6, null, null, null]);
    expect(shown(4)).toEqual([1, null, null, null, null]);

    const written = await toXlsxWorkbook(store);
    store.dispose();
    const xml = partText(written, "xl/worksheets/sheet1.xml");
    const cells = [...xml.matchAll(/<c r="([C-E]\d)"([^>]*?)(?:\/>|>(.*?)<\/c>)/gu)].map(
      ([, name, attributes, content]) => [name, attributes?.includes(" cm=") === true, content],
    );
    expect(cells).toEqual([
      ["C1", false, '<f t="array" ref="C1:C5">A1:A3*2</f><v>2</v>'],
      ["D1", false, '<f t="array" ref="D1:D2">A1:A3*3</f><v>3</v>'],
      ["E1", false, '<f t="array" ref="E1">TRANSPOSE(A1:A3)</f><v>1</v>'],
      ["C2", false, "<v>4</v>"],
      ["D2", false, "<v>6</v>"],
      ["C3", false, "<v>6</v>"],
      ["C4", false, "<v>#N/A</v>"],
      ["C5", false, "<v>#N/A</v>"],
    ]);
    expect(partNames(written)).not.toContain("xl/metadata.xml");

    const again = await sheetwriteWorkbookBackend.fromXlsxWorkbook(written);
    expect(filled_cells(again)).toEqual(filled_cells(imported));
  });

  it("refuses a dynamic array that overlaps another, with a warning, and keeps its saved values", async () => {
    const bytes = dynamic_array_file(
      '<row r="1"><c r="A1" cm="1"><f t="array" ref="A1:A3">_xlfn.SEQUENCE(3)</f><v>1</v></c></row>' +
        '<row r="2"><c r="A2" cm="1"><f t="array" ref="A2:A4">_xlfn.SEQUENCE(3)</f><v>1</v></c></row>' +
        '<row r="3"><c r="A3"><v>2</v></c></row><row r="4"><c r="A4"><v>3</v></c></row>',
    );
    const { warnings, onWarning: on_warning } = collectWarnings();

    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes, {
      onWarning: on_warning,
    });

    expect(filled_cells(imported)).toEqual([
      { row: 0, col: 0, value: formula("=SEQUENCE(3)") },
      { row: 1, col: 0, value: formula("=SEQUENCE(3)") },
      { row: 3, col: 0, value: { kind: "literal", value: 3 } },
    ]);
    expect(warnings.map((warning) => [warning.cell, warning.message])).toEqual([
      ["A2", "Array formula overlaps another one; the values saved in its cells were kept"],
    ]);
  });

  // A spill area that is not the formula's own must not be kept for every later
  // row and scanned for every value cell.
  it("reads a file whose dynamic arrays claim other cells' areas in linear time", async () => {
    const rows = 100_000;
    const parts: string[] = [];
    for (let row = 1; row <= rows; row++) {
      parts.push(
        `<row r="${row}"><c r="A${row}" cm="1"><f t="array" ref="A1:A1048576">1</f></c><c r="B${row}"><v>1</v></c></row>`,
      );
    }
    const bytes = dynamic_array_file(parts.join(""));

    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes);

    const column = cellsOf(imported).filter((cell) => cell.col === 1);
    expect(column.length).toBe(rows);
    expect(column.every((cell) => cell.value.kind === "literal" && cell.value.value === 1)).toBe(
      true,
    );
  }, 20_000);

  // A spill must not rebuild a column map of its whole row.
  it("writes a row of many spills in linear time", async () => {
    const width = 4_096;
    const height = 30;
    const snapshot = book([
      sheet("s1", "Wide", [Array.from({ length: width }, () => formula(`=SEQUENCE(${height})`))], {
        rowCount: height + 1,
        columns: columns(width),
      }),
    ]);
    const values = Array.from({ length: height }, (_, index) => index + 1);
    const spills = new Map([
      [
        "s1",
        Array.from({ length: width }, (_, col) => ({ row: 0, col, rows: height, cols: 1, values })),
      ],
    ]);

    const bytes = await sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot, undefined, { spills });

    const xml = partText(bytes, "xl/worksheets/sheet1.xml");
    const last = cellA1(height - 1, width - 1);
    expect(xml).toContain(`<c r="${last}"><v>${height}</v></c>`);
  }, 20_000);
});
