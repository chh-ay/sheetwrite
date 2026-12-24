import { beforeAll, describe, expect, it } from "bun:test";

import {
  formatNumber,
  fromXlsxTable,
  fromXlsxWorkbook,
  initSheetwrite,
  parseCellEntry,
  SheetwriteStore,
  toXlsxTable,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { shownNumberFormat } from "@sheetwrite/core/codec";

import { xlsxAddon } from "../src/index.js";
import manifest from "./fixtures/manifest.json" with { type: "json" };
import { BASE_STYLES_BODY, rawXlsx, stylesXml, worksheet } from "./raw-opc.js";
import {
  block,
  book,
  collectWarnings,
  editParts,
  fixture,
  formula,
  partNames,
  partText,
  range,
  sheet,
  sheetAt,
  styleAt,
  valuesOf,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

/** Two sheets with every workbook feature the codec writes natively. */
function round_trip_workbook(): WorkbookSnapshot {
  const amounts = range("inputs", 0, 1, 1, 1);
  const inputs = block([[45_000, 4], [45_001.5, 6], ["Merged note"]]);
  const styled_cell = inputs.cells[1];
  if (styled_cell) {
    styled_cell.style = {
      font: { color: "#112233", bold: true },
      fill: { solid: "#DDEEFF" },
      borders: {
        left: { style: "mediumDashed", color: "#334455" },
        right: { style: "mediumDashed", color: "#334455" },
        top: { style: "mediumDashed", color: "#334455" },
        bottom: { style: "mediumDashed", color: "#334455" },
      },
      alignment: { horizontal: "right", wrapText: true },
    };
  }
  return {
    ...book(
      [
        sheet("inputs", "Inputs", [], {
          rowCount: 3,
          columns: [
            {
              key: "when",
              header: "When",
              width: 111,
              numberFormat: "mmm d, yyyy h:mm AM/PM",
              numberLocale: "en-US",
              headerStyle: { font: { bold: true }, fill: { solid: "#EEEEEE" } },
              cellStyle: { alignment: { horizontal: "center" } },
            },
            {
              key: "amount",
              header: "Amount",
              width: 88,
              numberFormat: '$#,##0.00;[Red]($#,##0.00);"-"',
            },
          ],
          frozenRows: 1,
          frozenCols: 1,
          // Saved as Excel saves it: in the sheet view's active pane.
          activeCell: { row: 2, col: 1 },
          rowMeta: [[1, { height: 31, hidden: true }]],
          merges: [{ r0: 2, c0: 0, r1: 2, c1: 1 }],
          conditionalFormats: [
            {
              range: amounts,
              when: { kind: "greaterThan", value: 5 },
              style: { fill: { solid: "#FFEEAA" } },
            },
          ],
          rowGroups: [{ start: 0, end: 1, collapsed: false }],
          validationRules: [
            {
              id: "amount-range",
              range: amounts,
              condition: { kind: "number", comparison: { operator: "between", min: 0, max: 10 } },
              policy: "reject",
              helpText: "Enter an amount from 0 to 10",
            },
          ],
          protectedRanges: [{ id: "locked-date", ranges: [range("inputs", 0, 0, 1, 0)] }],
          notes: [
            { addr: { sheet: "inputs", row: 1, col: 0 }, text: "Imported source date" },
            // Shown with Show/Hide Note: Excel's `<x:Visible/>` carries it.
            { addr: { sheet: "inputs", row: 2, col: 1 }, text: "Check this rate", visible: true },
          ],
          sortKeys: [{ col: 1, ascending: false }],
          filters: [[1, { kind: "compare", op: "gte", value: 1 }]],
          cells: [inputs],
        }),
        sheet("calc", "Calc", [[formula("=SUM(Inputs!B1:B2)")], [formula("=Inputs!B1")]], {
          columns: [{ key: "result", header: "Result", width: 100, numberFormat: "0.00" }],
        }),
      ],
      { activeSheet: "calc", namedRanges: [{ name: "InputAmounts", range: amounts }] },
    ),
    documentId: "xlsx-round-trip",
    version: 7,
  };
}

it("keeps the formula of a cell that an earlier version's metadata links to another cell", async () => {
  const linked = block([[formula("=Inputs!A1")]]);
  const written = await toXlsxWorkbook(
    book([
      sheet("inputs", "Inputs", [["7"]]),
      sheet("calc", "Calc", [[null]], { cells: [linked] }),
    ]),
  );
  let links = 0;
  const link = (xml: string): string =>
    // The first sheet of the metadata is Inputs, which has no cells there either.
    xml.replace(/(&quot;|")cells\1:\[\]/u, (_, quote: string) => {
      links++;
      const value = '{"kind":"ref","target":{"sheet":"inputs","row":0,"col":0}}';
      const cell = `{"rowOffset":0,"colOffset":0,"value":${value}}`;
      const block = `{"startRow":0,"startCol":0,"rowCount":1,"colCount":1,"cells":[${cell}]}`;
      return `"cells":[${block}]`.replaceAll('"', quote);
    });
  const texts = partNames(written).filter((name) => /worksheets\/sheet|sharedStrings/u.test(name));
  const earlier = editParts(written, Object.fromEntries(texts.map((name) => [name, link])));
  expect(links).toBe(1);

  const { warnings, onWarning: on_warning } = collectWarnings();
  const imported = await fromXlsxWorkbook(earlier, { onWarning: on_warning });
  expect(valuesOf(imported, 1)).toEqual([formula("=Inputs!A1")]);
  expect(warnings).toContainEqual(
    expect.objectContaining({
      code: "invalid-metadata",
      message: expect.stringContaining('A cell can\'t hold a "ref" value'),
    }),
  );
});

describe("independent XLSX corpus", () => {
  it("imports LibreOffice-native formulas, styles, validations, comments, merges, and views", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await fromXlsxWorkbook(await fixture("libreoffice-rich.xlsx"), {
      onWarning: on_warning,
    });
    expect(warnings).toContainEqual(
      expect.objectContaining({
        code: "rich-text",
        cell: "C2",
        message: expect.stringContaining("Comment rich text"),
      }),
    );
    expect(imported.workbook.activeSheet).toBe("calc");
    expect(imported.workbook.namedRanges).toEqual([
      { name: "InputAmounts", range: range("inputs", 1, 0, 3, 0) },
    ]);
    expect(imported.sheets.map(({ id, name, visibility }) => [id, name, visibility])).toEqual([
      ["inputs", "Inputs", undefined],
      ["calc", "Calc", undefined],
      ["hidden", "Hidden", "hidden"],
    ]);
    const inputs = sheetAt(imported);
    expect([inputs.frozenRows, inputs.frozenCols]).toEqual([1, 1]);
    expect(inputs.merges).toContainEqual({ r0: 1, c0: 3, r1: 1, c1: 4 });
    const currency = styleAt(imported, 1, 1)?.numberFormat;
    expect(currency).toEqual({ code: "[$-409]\\$#,##0.00" });
    expect(formatNumber(2, "[$-409]\\$#,##0.00")).toBe("$2.00");
    expect(inputs.columns[4]?.visible).toBe(false);
    expect(inputs.validationRules?.[0]).toMatchObject({
      range: range("inputs", 1, 0, 3, 0),
      condition: { kind: "number", comparison: { operator: "between", min: 0, max: 10 } },
    });
    expect(inputs.notes).toEqual([
      { addr: { sheet: "inputs", row: 1, col: 2 }, text: "LibreOffice-authored note" },
    ]);
    const dotted = { color: "#334455", style: "dotted" };
    expect(styleAt(imported, 1, 2)).toMatchObject({
      font: { bold: true, color: "#112233" },
      fill: { solid: "#ddeeff" },
      alignment: { horizontal: "center" },
      borders: { top: dotted, right: dotted, bottom: dotted, left: dotted },
    });
    expect(valuesOf(imported, 1)).toEqual([
      formula("=SUM(Inputs!A2:A4)"),
      formula("=Inputs!B2+Inputs!B3"),
    ]);
  });

  // The compatibility page publishes each file's recorded warnings as its result.
  it.each(manifest.positive.map((entry) => [entry.file, entry.expectedWarnings] as const))(
    "imports %s with exactly the warnings its manifest records",
    async (file, expected) => {
      const { warnings, onWarning: on_warning } = collectWarnings();
      await fromXlsxWorkbook(await fixture(file), { onWarning: on_warning });
      const codes: string[] = warnings.map(({ code }) => code);
      expect(codes).toEqual(expected.map((warning) => (warning.split(":")[0] ?? warning).trim()));
    },
  );
});

/** What typing 007 gives in a cell of each column of a sheet. */
function typed_007(snapshot: WorkbookSnapshot, row: number, index = 0): Record<string, unknown> {
  const { id, columns } = sheetAt(snapshot, index);
  using store = SheetwriteStore.fromSnapshot(snapshot);
  return Object.fromEntries(
    columns.map((column, col) => {
      const { style } = store.getCell({ sheet: id, row, col });
      const { value } = parseCellEntry("007", shownNumberFormat(style, column));
      return [column.header, value.kind === "literal" ? value.value : value.kind];
    }),
  );
}

// Made by `toXlsxWorkbook` of 0.8.1 from npm. It wrote the cells of a `text` column as General.
it("keeps a text column of a file that 0.8.1 saved, in filled and in empty cells", async () => {
  const opened = await fromXlsxWorkbook(await fixture("sheetwrite-0.8.1-column-types.xlsx"));

  const numbers = { date: 7, dated: 7, number: 7, money: 7, general: 7, coded: 7, styled: 7 };
  expect(typed_007(opened, 0)).toEqual({ text: "007", ...numbers });
  expect(typed_007(opened, 4)).toEqual({ text: "007", ...numbers });
  expect(styleAt(opened, 0, 1)?.numberFormat).toBeUndefined();
});

// Made by 0.8.1, too. On the second sheet, A3 has the format 0.00 and C2 yyyy.
it("keeps the text and date columns of 0.8.1 beside a cell with a format of its own", async () => {
  const opened = await fromXlsxWorkbook(await fixture("sheetwrite-0.8.1-cell-formats.xlsx"));

  const formats = sheetAt(opened, 1).columns.map((column) => column.numberFormat);
  expect(formats).toEqual(["@", undefined, "m/d/yyyy"]);
  expect(typed_007(opened, 0, 1)).toEqual({ t: "007", g: 7, d: 7 });
  expect(typed_007(opened, 2, 1)).toEqual({ t: 7, g: 7, d: 7 });
  expect(typed_007(opened, 5, 1)).toEqual({ t: "007", g: 7, d: 7 });
});

it("keeps a column's Text format beside a cell with a format of its own", async () => {
  const column = { key: "code", header: "Code", width: 80, numberFormat: "@" };
  const codes = sheet("s", "S", [["007"], [5]], { columns: [column], rowCount: 3 });
  codes.cells[0]!.cells[1]!.style = { numberFormat: { code: "0.00" } };

  const opened = await fromXlsxWorkbook(await toXlsxWorkbook(book([codes])));

  expect([0, 1, 2].map((row) => typed_007(opened, row).Code)).toEqual(["007", 7, "007"]);
});

it("takes General from a file of today, where Excel changed a Text column to it", async () => {
  const column = { key: "code", header: "Code", width: 80, numberFormat: "@" };
  const saved = await toXlsxWorkbook(book([sheet("s", "S", [["007"]], { columns: [column] })]));
  const edited = editParts(saved, {
    "xl/styles.xml": (xml) => xml.replaceAll('numFmtId="49"', 'numFmtId="0"'),
  });

  expect(typed_007(await fromXlsxWorkbook(saved), 0)).toEqual({ Code: "007" });
  expect(typed_007(await fromXlsxWorkbook(edited), 0)).toEqual({ Code: 7 });
});

describe("table XLSX interchange", () => {
  it("round-trips values, empty cells, and reserved or duplicate headers", async () => {
    const store = new SheetwriteStore({
      activeSheet: "s",
      sheets: [
        {
          id: "s",
          name: "S",
          rowCount: 3,
          columns: [
            { key: "a", header: "__proto__", width: 80 },
            { key: "b", header: "__proto__", width: 80 },
            { key: "c", header: "constructor", width: 80 },
          ],
        },
      ],
    });
    store.applyTransaction({
      patches: (
        [
          [0, 0, "first"],
          [0, 1, 42.5],
          [2, 2, "third"],
        ] as const
      ).map(([row, col, value]) => ({
        op: "set" as const,
        addr: { sheet: "s", row, col },
        value: { kind: "literal" as const, value },
      })),
    });
    const data = await fromXlsxTable(await toXlsxTable(store.getWorkbook(), store));
    expect(Object.getPrototypeOf(data.columns)).toBeNull();
    expect(Object.keys(data.columns)).toEqual(["__proto__", "__proto___2", "constructor"]);
    expect(Reflect.get(data.columns, "__proto__")).toEqual(["first", null, null]);
    expect(data.columns.__proto___2).toEqual([42.5, null, null]);
    expect(Reflect.get(data.columns, "constructor")).toEqual([null, null, "third"]);
    store.dispose();
  });
});

describe("workbook OOXML fidelity", () => {
  it("is byte-deterministic and preserves supported workbook semantics", async () => {
    const source = round_trip_workbook();
    const { warnings, onWarning: on_warning } = collectWarnings();
    const first = await toXlsxWorkbook(source, { onWarning: on_warning });
    expect(first).toEqual(await toXlsxWorkbook(source));
    expect(warnings.map((warning) => warning.code)).toEqual([
      "unsupported-feature",
      "unsupported-feature",
    ]);
    const workbook_xml = partText(first, "xl/workbook.xml");
    expect(workbook_xml).toContain('fullCalcOnLoad="1"');
    expect(workbook_xml).toContain('name="InputAmounts"');
    const inputs_xml = partText(first, "xl/worksheets/sheet1.xml");
    for (const fragment of [
      '<mergeCell ref="A3:B3"/>',
      'state="frozen"',
      '<selection pane="bottomRight" activeCell="B3" sqref="B3"/>',
      'type="decimal"',
      "<conditionalFormatting",
    ]) {
      expect(inputs_xml).toContain(fragment);
    }
    expect(partText(first, "xl/styles.xml")).toContain("<dxfs count=");
    expect(partText(first, "xl/comments1.xml")).toContain("Imported source date");
    expect(partText(first, "xl/drawings/vmlDrawing1.vml")).toContain(
      "<x:Row>2</x:Row><x:Column>1</x:Column><x:Visible/></x:ClientData>",
    );
    expect(partText(first, "xl/worksheets/sheet2.xml")).toContain("SUM(Inputs!B1:B2)");

    const imported = await fromXlsxWorkbook(first);
    expect([imported.documentId, imported.version]).toEqual(["xlsx-round-trip", 7]);
    expect(imported.workbook).toEqual(source.workbook);
    expect(imported.sheets.map(({ id, name }) => [id, name])).toEqual([
      ["inputs", "Inputs"],
      ["calc", "Calc"],
    ]);
    // Every sheet field the source sets, other than its cells, comes back exactly.
    const { cells: _cells, ...expected } = sheetAt(source);
    const inputs = sheetAt(imported);
    expect(
      Object.fromEntries(Object.keys(expected).map((key) => [key, Reflect.get(inputs, key)])),
    ).toEqual(expected);
    const dashed = { color: "#334455", style: "mediumDashed" };
    expect(styleAt(imported, 0, 1)).toMatchObject({
      font: { bold: true, color: "#112233" },
      fill: { solid: "#ddeeff" },
      alignment: { horizontal: "right", wrapText: true },
      borders: { top: dashed, right: dashed, bottom: dashed, left: dashed },
    });
    expect(valuesOf(imported, 1)).toEqual(valuesOf(source, 1));
  });

  it("expands independently authored shared formula slaves", async () => {
    const imported = await fromXlsxWorkbook(await fixture("shared-formula.xlsx"));
    expect(valuesOf(imported)).toEqual([
      { kind: "literal", value: 1 },
      formula("=A1*2"),
      { kind: "literal", value: 2 },
      formula("=A2*2"),
      { kind: "literal", value: 3 },
      formula("=A3*2"),
    ]);
  });

  it("applies column styles declared after the sheet data to the column", async () => {
    const styles = stylesXml(
      BASE_STYLES_BODY.replace(
        '<fonts count="1"><font/></fonts>',
        '<fonts count="2"><font/><font><b/></font></fonts>',
      ).replace(
        /<cellXfs[\s\S]*<\/cellXfs>/,
        '<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0"/></cellXfs>',
      ),
    );
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await fromXlsxWorkbook(
      rawXlsx({
        styles,
        sheets: [
          {
            xml: worksheet(
              '<dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" t="e"><v>#FIELD!</v></c></row></sheetData><cols><col min="1" max="1" style="1"/></cols>',
            ),
          },
        ],
      }),
      { onWarning: on_warning },
    );
    expect(sheetAt(imported).columns[0]?.cellStyle).toEqual({ font: { bold: true } });
    expect(warnings.map((warning) => warning.code)).toEqual(["unsupported-cell-value"]);
  });
});

describe("bounded and corrupt XLSX inputs", () => {
  it("rejects adversarial corpus entries at typed, deterministic boundaries", async () => {
    // One shared code covers every import failure, so the reason proves the right guard fired.
    for (const [file, reason] of [
      ["traversal.xlsx", /unsafe part name/i],
      ["doctype.xlsx", /declares a document type/],
      ["corrupt-deflate.xlsx", /does not match its checksum/],
    ] as const) {
      await expect(fromXlsxWorkbook(await fixture(file)), file).rejects.toMatchObject({
        code: "xlsx-import-failed",
        message: expect.stringMatching(reason),
      });
    }
    for (const [file, resource] of [
      ["deep-xml.xlsx", "maxXmlDepth"],
      ["compression-ratio.xlsx", "maxCompressionRatio"],
    ] as const) {
      await expect(fromXlsxWorkbook(await fixture(file)), file).rejects.toMatchObject({
        code: "xlsx-resource-limit",
        resource,
        operation: "xlsx-import",
      });
    }
  });

  it("validates the shared table/workbook resource contract before codec allocation", async () => {
    const positive = await fixture("sheetwrite-libreoffice-positive.xlsx");
    const too_large = {
      code: "xlsx-resource-limit",
      resource: "maxInputBytes",
      actual: positive.byteLength,
      limit: 16,
    };
    const input_limit = { resourceLimits: { maxInputBytes: 16 } };
    await expect(fromXlsxWorkbook(positive, input_limit)).rejects.toMatchObject(too_large);
    await expect(fromXlsxTable(positive, input_limit)).rejects.toMatchObject(too_large);
    for (const [resource, options] of [
      ["maxCells", { maxCells: 0 }],
      ["maxXmlDepth", { resourceLimits: { maxXmlDepth: 1.5 } }],
      ["maxRowsPerSheet", { resourceLimits: { maxRowsPerSheet: Number.MAX_SAFE_INTEGER + 1 } }],
      ["maxRowsPerSheet", { resourceLimits: { maxRowsPerSheet: 1_048_577 } }],
      ["maxColumnsPerSheet", { resourceLimits: { maxColumnsPerSheet: 16_385 } }],
    ] as const) {
      await expect(fromXlsxWorkbook(positive, options)).rejects.toMatchObject({
        code: "xlsx-invalid-options",
        context: { resource },
      });
    }
    await expect(
      fromXlsxWorkbook(positive, { resourceLimits: { maxXmlTextBytes: 4 } }),
    ).rejects.toMatchObject({ code: "xlsx-resource-limit" });
    await expect(
      fromXlsxWorkbook(
        rawXlsx({ sheets: [{ xml: worksheet('<dimension ref="A1:B2:C3"/><sheetData/>') }] }),
      ),
    ).rejects.toMatchObject({
      code: "xlsx-import-failed",
      message: expect.stringMatching(/A1:B2:C3/),
    });
    await expect(toXlsxWorkbook(round_trip_workbook(), { maxCells: 1 })).rejects.toMatchObject({
      code: "xlsx-resource-limit",
    });
    const controller = new AbortController();
    controller.abort(new Error("cancelled workbook import"));
    await expect(fromXlsxWorkbook(positive, { signal: controller.signal })).rejects.toThrow(
      "cancelled workbook import",
    );
  });
});

describe("circular references", () => {
  // Excel saves a loop's values and marks its formulas and their readers
  // `ca="1"`; when it opens the file it shows the saved values, as the loop
  // does not calculate, until an edit reaches the loop.
  it("keep the values Excel saved until an edit reaches the loop", async () => {
    const bytes = rawXlsx({
      sheets: [
        {
          name: "Loop",
          xml: worksheet(
            '<sheetData><row r="1">' +
              '<c r="A1"><f ca="1">B1</f><v>3</v></c>' +
              '<c r="B1"><f ca="1">C1+A1</f><v>3</v></c>' +
              '<c r="C1"><v>3</v></c>' +
              '<c r="D1"><f ca="1">A1*2</f><v>6</v></c>' +
              '<c r="E1"><f>C1*10</f><v>999</v></c>' +
              "</row></sheetData>",
          ),
        },
      ],
    });
    const snapshot = await fromXlsxWorkbook(bytes);
    const store = SheetwriteStore.fromSnapshot(snapshot);
    const sheet = snapshot.sheets[0]!.id;
    const row = () => [0, 1, 2, 3, 4].map((col) => store.getCell({ sheet, row: 0, col }).resolved);
    expect(row()).toEqual([3, 3, 3, 6, 30]);
    expect(store.circularReferences()).toEqual([
      [
        { sheet, row: 0, col: 0 },
        { sheet, row: 0, col: 1 },
      ],
    ]);

    store.applyTransaction({
      patches: [
        { op: "set", addr: { sheet, row: 0, col: 2 }, value: { kind: "literal", value: 5 } },
      ],
    });
    expect(row()).toEqual([0, 0, 5, 0, 50]);
    store.dispose();
  });

  it("keep saved texts and errors too, in every row", async () => {
    const loop = (row: number, type: string, saved: string) =>
      `<row r="${row}"><c r="A${row}" t="${type}"><f ca="1">A${row}</f><v>${saved}</v></c></row>`;
    const rows = [loop(1, "str", ""), loop(2, "e", "#N/A"), loop(5_000, "str", "late")];
    const snapshot = await fromXlsxWorkbook(
      rawXlsx({ sheets: [{ xml: worksheet(`<sheetData>${rows.join("")}</sheetData>`) }] }),
    );

    const cells = sheetAt(snapshot).cells.flatMap((block) =>
      block.cells.map(({ rowOffset: row, saved }) => [block.startRow + row, saved]),
    );
    expect(cells).toEqual([
      [0, { kind: "literal", value: "" }],
      [1, { kind: "error", error: "#N/A" }],
      [4_999, { kind: "literal", value: "late" }],
    ]);
  });
});

describe("an export from a store", () => {
  /** A sheet for each feature that needs more of its cells than their place in the file. */
  function features(): WorkbookSnapshot {
    const thick = block([["thick"]]);
    const prices = [["Price"], [1], [2.5]];
    const formats = block(prices);
    const [thick_cell] = thick.cells;
    const price = formats.cells[2];
    if (thick_cell)
      thick_cell.style = {
        borders: {
          left: { style: "thick", color: "#334455" },
          right: { style: "thick", color: "#334455" },
          top: { style: "thick", color: "#334455" },
          bottom: { style: "thick", color: "#334455" },
        },
      };
    if (price) price.style = { numberFormat: { code: "0.00" } };
    return book([
      sheet("plain", "Plain", [
        [1, "text"],
        [formula("=A1+1"), formula("=[Rates.xlsx]Data!A1")],
      ]),
      sheet("thick", "Thick", [["thick"]], { cells: [thick] }),
      sheet("links", "Links", [["Sheetwrite"]], {
        hyperlinks: [
          {
            id: "l",
            ranges: [range("links", 0, 0, 0, 0)],
            target: { kind: "external", url: "https://example.com/" },
          },
        ],
      }),
      sheet("filter", "Filter", prices, {
        cells: [formats],
        autoFilter: { range: range("filter", 0, 0, 2, 0) },
        filters: [[0, { kind: "values", values: [2.5] }]],
      }),
      sheet("totals", "Totals", [["Amount"], [1], [2], [formula("=SUBTOTAL(109,Sales[Amount])")]], {
        tables: [
          {
            id: "t",
            name: "Sales",
            range: range("totals", 0, 0, 3, 0),
            columns: [{ id: "c", name: "Amount" }],
            headerRow: true,
            totalsRow: true,
          },
        ],
      }),
    ]);
  }

  it("has the same parts as one from the store's snapshot", async () => {
    const store = SheetwriteStore.fromSnapshot(features());
    const snapshot = store.exportSnapshot();
    const expected = await toXlsxWorkbook(snapshot);
    for (const { id } of snapshot.sheets) {
      // Alone, so that no other sheet's needs give this one its cells.
      const alone = { ...snapshot, workbook: { ...snapshot.workbook, activeSheet: id } };
      alone.sheets = snapshot.sheets.flatMap((other) =>
        other.id === id ? { ...other, order: 0 } : [],
      );
      const of_store = await toXlsxWorkbook(SheetwriteStore.fromSnapshot(alone));
      const of_snapshot = await toXlsxWorkbook(alone);
      expect(partNames(of_store)).toEqual(partNames(of_snapshot));
      for (const name of partNames(of_snapshot)) {
        if (name.endsWith(".xml"))
          expect(partText(of_store, name)).toBe(partText(of_snapshot, name));
      }
    }
    expect(partText(expected, "xl/worksheets/sheet1.xml")).toContain("<f>[1]Data!A1</f>");
    store.dispose();
  });

  it("counts the store's cells against the limit", async () => {
    const store = SheetwriteStore.fromSnapshot(
      book([
        sheet("s", "S", [
          [1, 2],
          [3, 4],
        ]),
      ]),
    );
    await expect(toXlsxWorkbook(store, { maxCells: 3 })).rejects.toMatchObject({
      code: "xlsx-resource-limit",
    });
    expect((await toXlsxWorkbook(store, { maxCells: 4 })).length).toBeGreaterThan(0);
    store.dispose();
  });
});
