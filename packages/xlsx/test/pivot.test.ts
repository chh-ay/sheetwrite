import { beforeAll, describe, expect, it } from "bun:test";

import {
  fromXlsxWorkbook,
  initSheetwrite,
  PIVOT_CALCULATED_FIELD_BASE,
  PIVOT_GROUP_FIELD_BASE,
  type PivotDefinition,
  type PivotFilter,
  type SheetSlicer,
  type SheetSnapshot,
  SheetwriteStore,
  toXlsxWorkbook,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { shownNumberFormat } from "@sheetwrite/core/codec";

import { xlsxAddon } from "../src/index.js";
import { preparePivots } from "../src/pivot.js";
import { createCodecContext } from "../src/resources.js";
import { StylesRegistry } from "../src/styles.js";
import { packageProblems } from "./raw-opc.js";
import {
  block,
  book,
  cellTexts,
  cellsOf,
  collectWarnings,
  editParts,
  fixture,
  partNames,
  partText,
  range,
  sheet,
  sheetNamed,
  withoutSidecar,
  columns,
} from "./workbook-fixtures.js";

const SAMPLE = "preserve-ExcelPivotTableSample.xlsx";
const TABLE_ONE = "xl/pivotTables/pivotTable1.xml";
const TABLE_TWO = "xl/pivotTables/pivotTable2.xml";
const CACHE_ONE = "xl/pivotCache/pivotCacheDefinition1.xml";
/** Show All Items on the sample's row fields, which keeps a pivot an opaque part. */
const ROW_FIELD = '<pivotField axis="axisRow" showAll="0">';
const ROW_FIELD_SHOWING_ALL = '<pivotField axis="axisRow" showAll="1">';
/** Serials of the sample's dates: 2022-01-01, 2022-01-03, 2022-11-11 and 2022-11-13. */
const [JAN_1, JAN_3, NOV_11, NOV_13] = [44562, 44564, 44876, 44878];
const DATA_RANGE = range("data", 0, 0, 5, 3);

const cell_count = (owner: SheetSnapshot) =>
  owner.cells.reduce((total, entry) => total + entry.cells.length, 0);

/** The sample with `find` replaced by `replace` in both of its pivot tables. */
async function edited_sample(find: string, replace: string, parts = [TABLE_ONE, TABLE_TWO]) {
  const sample = await fixture(SAMPLE);
  return editParts(
    sample,
    Object.fromEntries(parts.map((part) => [part, (xml: string) => xml.replace(find, replace)])),
  );
}

/** A data sheet and a report sheet that holds `pivots`. */
function authored(pivots: PivotDefinition[]): WorkbookSnapshot {
  return book(
    [
      sheet("data", "Data", [
        ["Region", "Product", "Units", "Flag"],
        ["East", "Pen", 3, true],
        ["West", "Pen", 5, false],
        ["East", "Ink", 2.5, null],
        ["West", "Ink", 7, true],
        ["North", "Pen", 1, false],
      ]),
      sheet("report", "Report", [[null, null, null, null]], { rowCount: 20, pivots }),
    ],
    { activeSheet: "report" },
  );
}

const pivot_on = (overrides: Partial<PivotDefinition>): PivotDefinition => ({
  id: "units",
  name: "Units",
  source: { range: DATA_RANGE },
  anchor: { row: 0, col: 0 },
  rows: [0],
  columns: [],
  values: [{ field: 2, aggregation: "SUM" }],
  ...overrides,
});

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("XLSX pivot tables", () => {
  it("maps Excel's range and table pivots, hidden items and page fields to definitions", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const snapshot = await fromXlsxWorkbook(await fixture(SAMPLE), { onWarning: on_warning });
    const source = sheetNamed(snapshot, "Tabelle1");
    const values: PivotDefinition["values"] = [
      { field: 1, aggregation: "SUM", name: "Summe von Field2" },
    ];

    expect(sheetNamed(snapshot, "Tabelle2").pivots).toEqual([
      {
        id: "xlsx-pivot-2-1",
        name: "PivotTable1",
        source: { range: range(source.id, 0, 0, 3, 2) },
        anchor: { row: 2, col: 0 },
        rows: [0],
        columns: [2],
        values,
        filters: [
          { field: 0, only: ["a", "c"] },
          { field: 2, only: [JAN_1, JAN_3] },
        ],
        savedOutput: {
          rows: 5,
          cols: 4,
          // prettier-ignore
          cells: [
            "Summe von Field2", "Spaltenbeschriftungen", null, null,
            "Zeilenbeschriftungen", JAN_1, JAN_3, "Gesamtergebnis",
            "a", 1, null, 1,
            "c", null, 3, 3,
            "Gesamtergebnis", 1, 3, 4,
          ],
        },
      },
    ]);
    expect(sheetNamed(snapshot, "Tabelle3").pivots).toEqual([
      {
        id: "xlsx-pivot-3-1",
        name: "PivotTable1",
        source: { table: source.tables?.[0]?.id ?? "" },
        // Excel's report filter row and the blank row below it come first.
        anchor: { row: 0, col: 0 },
        rows: [0],
        columns: [],
        values,
        filters: [{ field: 2, only: [NOV_11, NOV_13] }],
        savedOutput: {
          rows: 6,
          cols: 2,
          cells: [
            "Field3",
            "(Mehrere Elemente)",
            null,
            null,
            "Zeilenbeschriftungen",
            "Summe von Field2",
            "x",
            11,
            "z",
            33,
            "Gesamtergebnis",
            44,
          ],
        },
      },
    ]);
    // The pivot owns Excel's rendered output, page filter included, so the
    // sheets keep none of its cells.
    expect(cell_count(sheetNamed(snapshot, "Tabelle2"))).toBe(0);
    expect(cell_count(sheetNamed(snapshot, "Tabelle3"))).toBe(0);
    expect(
      snapshot.workbook.xlsxSource?.parts.some((part) => part.name.includes("pivot")) ?? false,
    ).toBe(false);
    expect(warnings.filter((warning) => warning.message.includes("Pivot"))).toEqual([]);
  });

  it("computes an imported pivot, formulas over it and a refreshable saved XLSX without persisting derived cells", async () => {
    const imported = await fromXlsxWorkbook(await fixture(SAMPLE));
    const report = sheetNamed(imported, "Tabelle3");
    report.rowCount = Math.max(report.rowCount, 10);
    const store = SheetwriteStore.fromSnapshot(imported);
    expect(store.getCell({ sheet: report.id, row: 5, col: 1 }).resolved).toBe(44);
    expect(store.getPivotResult(report.id, "xlsx-pivot-3-1")?.status).toBe("ok");
    const sum = { sheet: report.id, row: 8, col: 0 };
    const patch = {
      op: "set" as const,
      addr: sum,
      value: { kind: "formula" as const, src: "=SUM(B4:B5)" },
    };
    expect(store.applyTransaction({ patches: [patch] }).status).toBe("applied");
    expect(store.getCell(sum).resolved).toBe(44);
    const exported = store.exportSnapshot();
    expect(cell_count(sheetNamed(exported, "Tabelle3"))).toBe(1);
    store.dispose();

    const saved = await toXlsxWorkbook(exported);
    expect(partText(saved, "xl/pivotCache/pivotCacheDefinition1.xml")).toContain(
      'refreshOnLoad="1"',
    );
    expect(partNames(saved)).not.toContain("xl/pivotCache/pivotCacheRecords1.xml");
    const reopened = await fromXlsxWorkbook(saved);
    expect(reopened.sheets.map((entry) => entry.pivots)).toEqual(
      imported.sheets.map((entry) => entry.pivots),
    );
    const restored = SheetwriteStore.fromSnapshot(reopened);
    expect(restored.getCell({ sheet: report.id, row: 5, col: 1 }).resolved).toBe(44);
    expect(restored.getCell(sum).resolved).toBe(44);
    restored.dispose();
  });

  it.each<[string, PivotDefinition["collapsed"], string]>([
    [
      "one item",
      [{ field: 0, items: ["North"] }],
      '<item x="0"/><item x="1" sd="0"/><item x="2"/>',
    ],
    [
      "every item but one",
      [{ field: 0, all: true, items: ["North"] }],
      '<item x="0" sd="0"/><item x="1"/><item x="2" sd="0"/>',
    ],
    [
      "every item",
      [{ field: 0, all: true }],
      '<item x="0" sd="0"/><item x="1" sd="0"/><item x="2" sd="0"/>',
    ],
  ])("collapses %s in the file, as Excel saves it", async (_name, collapsed, items) => {
    const pivot = pivot_on({ rows: [0, 1], columns: [], collapsed });
    const bytes = await toXlsxWorkbook(authored([pivot]));

    // East, North, West.
    expect(partText(bytes, TABLE_ONE)).toContain(`<items count="4">${items}<item t="default"/>`);
  });

  // As Excel 16.0.20625 writes them. The items are East, North and West.
  const without_north = '<item x="0"/><item x="1" h="1"/><item x="2"/>';
  const every_item = '<item x="0"/><item x="1"/><item x="2"/>';
  it.each<[string, PivotFilter, string, string, string, string[]?]>([
    ["(All)", { field: 0 }, "", every_item, '<pageField fld="0" hier="-1"/>'],
    [
      "one item",
      { field: 0, only: ["North"] },
      "",
      every_item,
      '<pageField fld="0" item="1" hier="-1"/>',
    ],
    [
      "some items",
      { field: 0, only: ["East", "West"] },
      ' multipleItemSelectionAllowed="1"',
      without_north,
      '<pageField fld="0" hier="-1"/>',
    ],
    [
      "all but one item, new ones included",
      { field: 0, allBut: ["North"] },
      ' multipleItemSelectionAllowed="1" includeNewItemsInFilter="1"',
      without_north,
      '<pageField fld="0" hier="-1"/>',
    ],
    [
      "none of today's items, new ones included",
      { field: 0, allBut: ["East", "North", "West"] },
      ' multipleItemSelectionAllowed="1" includeNewItemsInFilter="1"',
      '<item x="0" h="1"/><item x="1" h="1"/><item x="2" h="1"/>',
      '<pageField fld="0" hier="-1"/>',
      // Excel opens the file, but ticks the first item and shows its values.
      [expect.stringContaining("Excel can show another item instead")],
    ],
    [
      "every item, new ones included",
      { field: 0, allBut: [] },
      ' includeNewItemsInFilter="1"',
      every_item,
      '<pageField fld="0" hier="-1"/>',
    ],
  ])("writes and reads a filter at %s", async (_name, filter, settings, items, page, lost = []) => {
    for (const on_rows of [false, true]) {
      // On a row field, (All) is no filter, and a single item is hidden items as any other choice.
      if (on_rows && !("allBut" in filter) && filter.only?.length !== 2) continue;
      const pivot = pivot_on({ rows: [on_rows ? 0 : 1], filters: [filter] });
      const { warnings, onWarning: on_warning } = collectWarnings();
      const bytes = await toXlsxWorkbook(authored([pivot]), { onWarning: on_warning });

      const xml = partText(bytes, TABLE_ONE);
      const own_settings = on_rows
        ? settings.replace(' multipleItemSelectionAllowed="1"', "")
        : settings;
      const axis = on_rows ? "axisRow" : "axisPage";
      const sort = on_rows ? ' sortType="ascending"' : "";
      expect(xml).toContain(`<pivotField axis="${axis}"${own_settings} showAll="0"${sort}>`);
      expect(xml).toContain(`<items count="4">${items}<item t="default"/></items>`);
      if (!on_rows) expect(xml).toContain(page);
      const messages = warnings.map((warning) => warning.message);
      expect(messages.filter((message) => message.includes("Pivot"))).toEqual(lost);

      const read = await fromXlsxWorkbook(withoutSidecar(bytes));
      expect(sheetNamed(read, "Report").pivots?.[0]?.filters).toEqual([filter]);
    }
  });

  it("keeps a chosen item that is the only one left, or says that the file can't", async () => {
    const saved_with = async (pivot: PivotDefinition) => {
      const snapshot = authored([pivot]);
      for (const { cells } of sheetNamed(snapshot, "Data").cells) {
        for (const cell of cells) {
          if (cell.value.kind === "literal" && ["West", "North"].includes(String(cell.value.value)))
            cell.value = { kind: "literal", value: "East" };
        }
      }
      const { warnings, onWarning: on_warning } = collectWarnings();
      const bytes = await toXlsxWorkbook(snapshot, { onWarning: on_warning });
      const read = await fromXlsxWorkbook(withoutSidecar(bytes));
      const about = warnings.filter((warning) => warning.message.includes("keeps chosen items"));
      return [sheetNamed(read, "Report").pivots?.[0]?.filters, about.length];
    };

    const filters: PivotFilter[] = [{ field: 0, only: ["East"] }];
    expect(await saved_with(pivot_on({ rows: [1], filters }))).toEqual([filters, 0]);
    expect(await saved_with(pivot_on({ rows: [0], filters }))).toEqual([undefined, 1]);
  });

  it("round-trips aggregations, Show Values As shares, totals, subtotals, sorting, layout, style, Enable Show Details, +/- Buttons, blank or logical filters, and label and value filters", async () => {
    const pivot = pivot_on({
      name: "Units by region",
      anchor: { row: 2, col: 1 },
      columns: [1],
      values: [
        { field: 2, aggregation: "SUM", name: "Total units" },
        { field: 2, aggregation: "COUNT" },
        { field: 0, aggregation: "COUNTA" },
        { field: 2, aggregation: "AVERAGE" },
        { field: 2, aggregation: "MIN" },
        { field: 2, aggregation: "MAX" },
        { field: 2, aggregation: "SUM", showValuesAs: { calculation: "percentOfColumnTotal" } },
      ],
      filters: [
        { field: 0, only: ["East", "West"] },
        { field: 3, only: [true, null] },
      ],
      labelFilters: [
        { field: 0, op: "notContains", value: "or*" },
        { field: 1, op: "between", value: 2, to: 4 },
      ],
      valueFilters: [
        { field: 0, valueField: 3, top: "bottom", count: 10, by: "percent" },
        { field: 1, valueField: 0, op: "gt", value: 100 },
      ],
      sort: [{ axis: "rows", field: 0, descending: true }],
      rowTotals: false,
      columnTotals: false,
      subtotals: false,
      layout: "tabular",
      enableShowDetails: false,
      showExpandButtons: false,
      style: { name: "PivotStyleMedium9", rowHeaders: false, bandedRows: true },
    });
    const saved = await toXlsxWorkbook(authored([pivot]));
    expect(partNames(saved)).toContain(TABLE_ONE);
    expect(partText(saved, TABLE_ONE)).toContain(
      '<pivotTableStyleInfo name="PivotStyleMedium9" showRowHeaders="0" showColHeaders="1" showRowStripes="1" showColStripes="0" showLastColumn="1"/>',
    );
    // A share is written as Excel writes it: its calculation and the built-in 0.00% format.
    expect(partText(saved, TABLE_ONE)).toContain(
      'fld="2" showDataAs="percentOfCol" baseField="0" baseItem="0" numFmtId="10"/>',
    );
    expect(sheetNamed(await fromXlsxWorkbook(saved), "Report").pivots).toEqual([pivot]);
  });

  // Excel: https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80
  it.each<[string, Partial<PivotDefinition>]>([
    [
      "outline form with subtotals at the bottom, repeated labels and blank rows",
      { rows: [0, 1], layout: "outline", subtotals: "bottom", repeatLabels: true, blankRows: true },
    ],
    [
      "tabular form with Field Settings that differ from the pivot's",
      {
        rows: [0, 1, 3],
        layout: "tabular",
        repeatLabels: true,
        fields: [
          {
            field: 0,
            name: "Area",
            repeatLabels: false,
            blankRowAfter: true,
            pageBreakAfter: true,
          },
          { field: 1, layout: "outline", subtotals: "none", subtotalsAtTop: false },
        ],
      },
    ],
    [
      "compact form with one field's labels repeated",
      { rows: [0, 1], columns: [3], fields: [{ field: 0, repeatLabels: true }] },
    ],
  ])("round-trips the report layout of %s", async (_layout, layout) => {
    const pivot = pivot_on(layout);
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(authored([pivot]), { onWarning: on_warning });
    expect(warnings).toEqual([]);
    expect(sheetNamed(await fromXlsxWorkbook(saved), "Report").pivots).toEqual([pivot]);
  });

  // Excel 16.0.20625's Design › Grand Totals: the attributes it writes for each choice.
  it.each<[string, string, Pick<PivotDefinition, "rowTotals" | "columnTotals">]>([
    ["On for Rows and Columns", "", {}],
    ["On for Rows Only", 'rowGrandTotals="0"', { rowTotals: false }],
    ["On for Columns Only", 'colGrandTotals="0"', { columnTotals: false }],
    [
      "Off for Rows and Columns",
      'rowGrandTotals="0" colGrandTotals="0"',
      { rowTotals: false, columnTotals: false },
    ],
  ])("reads and writes Excel's grand totals %s", async (_choice, attributes, totals) => {
    const saved = await toXlsxWorkbook(authored([pivot_on({ columns: [1] })]));
    const from_excel = withoutSidecar(
      editParts(saved, {
        [TABLE_ONE]: (xml) =>
          xml.replace("<pivotTableDefinition ", `<pivotTableDefinition ${attributes} `),
      }),
    );
    const [pivot] = sheetNamed(await fromXlsxWorkbook(from_excel), "Report").pivots ?? [];
    expect({ rowTotals: pivot?.rowTotals, columnTotals: pivot?.columnTotals }).toEqual({
      rowTotals: totals.rowTotals,
      columnTotals: totals.columnTotals,
    });
    const written = partText(
      await toXlsxWorkbook(authored([pivot_on({ columns: [1], ...totals })])),
      TABLE_ONE,
    );
    const written_attributes = [...written.matchAll(/\w+GrandTotals="0"/gu)].map(
      (match) => match[0],
    );
    expect(written_attributes).toEqual(attributes.split(" ").filter(Boolean));
  });

  it("keeps pivots that OOXML cannot express in Sheetwrite metadata, with a warning", async () => {
    const distinct = pivot_on({
      id: "distinct",
      name: "Distinct products",
      values: [{ field: 1, aggregation: "DISTINCTCOUNT" }],
    });
    const orphan = pivot_on({
      id: "orphan",
      name: "Deleted source",
      source: { range: range("gone", 0, 0, 9, 1), invalid: true },
      anchor: { row: 10, col: 0 },
      values: [{ field: 1, aggregation: "SUM" }],
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(authored([distinct, orphan]), { onWarning: on_warning });

    expect(partNames(saved).some((part) => part.includes("pivot"))).toBe(false);
    expect(warnings.map((warning) => warning.message)).toEqual([
      expect.stringContaining("Distinct products was not written as a native pivot"),
      expect.stringContaining("Deleted source was not written as a native pivot"),
    ]);
    expect(sheetNamed(await fromXlsxWorkbook(saved), "Report").pivots).toEqual([distinct, orphan]);
  });

  it("restores only metadata-only pivots once another application deleted the native one", async () => {
    const metadata_only = pivot_on({
      id: "distinct",
      name: "Distinct",
      anchor: { row: 10, col: 0 },
      values: [{ field: 1, aggregation: "DISTINCTCOUNT" }],
    });
    const saved = await toXlsxWorkbook(authored([pivot_on({}), metadata_only]));
    // Deleting the pivot in Excel removes its relationship but keeps the metadata sheet.
    const without_pivot = (xml: string) =>
      xml.replace(/<Relationship [^>]*\/pivotTable"[^>]*\/>/g, "");
    const edited = editParts(
      saved,
      Object.fromEntries(
        partNames(saved)
          .filter((part) => part.endsWith(".rels"))
          .map((part) => [part, without_pivot]),
      ),
    );
    expect(sheetNamed(await fromXlsxWorkbook(edited), "Report").pivots).toEqual([metadata_only]);
  });

  it("leaves out a pivot whose source sheet is gone, and keeps the values it showed", async () => {
    const distinct = pivot_on({
      name: "Distinct products",
      values: [{ field: 1, aggregation: "DISTINCTCOUNT" }],
    });
    const store = SheetwriteStore.fromSnapshot(authored([distinct]));
    const shown = store.getPivotResult("report", distinct.id)?.cells ?? [];
    const saved = await toXlsxWorkbook(store);
    store.dispose();
    const without_source = editParts(saved, {
      "xl/workbook.xml": (xml) => xml.replace(/<sheet name="Data"[^>]*>/u, ""),
    });
    const { warnings, onWarning: on_warning } = collectWarnings();

    const report = sheetNamed(
      await fromXlsxWorkbook(without_source, { onWarning: on_warning }),
      "Report",
    );

    expect(report.pivots).toBeUndefined();
    const kept = report.cells.flatMap(({ cells }) => cells.map(({ value }) => value));
    expect(shown).toHaveLength(10);
    expect(kept).toEqual(shown.map((value) => ({ kind: "literal", value })));
    expect(warnings).toContainEqual({
      code: "unsupported-feature",
      message:
        "Pivot table Distinct products was left out because its source is not in the file; its cells keep their values",
      sheet: "Report",
    });
  });

  it("gives each written cache its own x14 pivotCacheId, which slicer caches name", async () => {
    // A grouping of its own keeps the second pivot off the first one's cache.
    const second = pivot_on({
      id: "second",
      name: "Second",
      anchor: { row: 10, col: 0 },
      groups: [{ field: 2, numbers: { by: 5 } }],
    });
    const saved = await toXlsxWorkbook(authored([pivot_on({}), second]));
    const ids = [1, 2].map(
      (number) =>
        partText(saved, `xl/pivotCache/pivotCacheDefinition${number}.xml`).match(
          /<x14:pivotCacheDefinition pivotCacheId="(\d+)"\/>/,
        )?.[1],
    );
    expect(ids).not.toContain(undefined);
    expect(new Set(ids).size).toBe(2);
  });

  it("lists the items of the fields a save names, such as a connected slicer's", () => {
    const snapshot = authored([pivot_on({})]);
    const context = createCodecContext("export");
    const formats = {
      setUsualFormat() {},
      placeOfFormat: () => 0,
      placeOfChange: () => 0,
      numberFormatId: () => 0,
    };
    const flag_cache = (itemized?: ReadonlyMap<string, ReadonlySet<number>>) => {
      const write = preparePivots(
        snapshot,
        snapshot.sheets,
        new StylesRegistry(context, formats),
        context,
        {
          ...(itemized ? { itemizedFields: itemized } : {}),
        },
      );
      const cache = write?.parts.find((part) => part.name.includes("pivotCacheDefinition"));
      const bytes =
        cache && "data" in cache && cache.data instanceof Uint8Array ? cache.data : undefined;
      return new TextDecoder().decode(bytes).match(/<cacheField name="Flag".*?<\/cacheField>/)?.[0];
    };
    expect(flag_cache()).not.toContain("<b ");
    expect(flag_cache(new Map([["units", new Set([3])]]))).toContain(
      '<b v="0"/><b v="1"/><m/></sharedItems>',
    );
  });

  it("gives new pivots part names and cache ids that preserved pivots do not use", async () => {
    const imported = await fromXlsxWorkbook(await edited_sample(ROW_FIELD, ROW_FIELD_SHOWING_ALL));
    const source = sheetNamed(imported, "Tabelle1");
    source.pivots = [
      pivot_on({
        id: "added",
        name: "Added",
        source: { range: range(source.id, 0, 0, 3, 2) },
        anchor: { row: 0, col: 6 },
        values: [{ field: 1, aggregation: "SUM" }],
      }),
    ];

    const saved = await toXlsxWorkbook(imported);
    const cache_ids = [
      ...partText(saved, "xl/workbook.xml").matchAll(/<pivotCache cacheId="(\d+)"/g),
    ].map((match) => match[1]);
    expect(new Set(cache_ids).size).toBe(3);
    expect(partText(saved, TABLE_ONE)).toContain(ROW_FIELD_SHOWING_ALL);
    const reopened = await fromXlsxWorkbook(saved);
    expect(sheetNamed(reopened, "Tabelle1").pivots?.map((pivot) => pivot.id)).toEqual(["added"]);
    expect(
      reopened.workbook.xlsxSource?.graphs.filter((graph) => graph.type.endsWith("/pivotTable")),
    ).toHaveLength(2);
  });

  // Excel: https://support.microsoft.com/en-us/office/design-the-layout-and-format-of-a-pivottable-a9600265-95bf-4900-868e-641133c05a80
  it.each([
    [
      "the outline layout",
      '<pivotField axis="axisRow" showAll="0">',
      '<pivotField axis="axisRow" compact="0" showAll="0">',
      { layout: "outline" },
    ],
    [
      "the Product summary",
      'baseItem="0"/>',
      'baseItem="0" subtotal="product"/>',
      { values: [{ field: 1, aggregation: "PRODUCT", name: "Summe von Field2" }] },
    ],
    [
      "an empty-cell caption",
      "<pivotTableDefinition ",
      '<pivotTableDefinition missingCaption="-" ',
      { emptyCellText: "-" },
    ],
    [
      "Repeat All Item Labels",
      '<x14:pivotTableDefinition hideValuesRow="1"',
      '<x14:pivotTableDefinition hideValuesRow="1" fillDownLabelsDefault="1"',
      { repeatLabels: true },
    ],
  ] as const)("imports a pivot with %s", async (_feature, find, replace, expected) => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const snapshot = await fromXlsxWorkbook(await edited_sample(find, replace, [TABLE_ONE]), {
      onWarning: on_warning,
    });
    expect(sheetNamed(snapshot, "Tabelle2").pivots?.[0]).toMatchObject(expected);
    expect(warnings.filter((warning) => warning.part === TABLE_ONE)).toEqual([]);
  });

  // Excel's manual order is the order of a field's items; typing an item's
  // name over another's label makes one.
  // https://support.microsoft.com/en-us/excel/rename-a-field-or-item-in-a-pivottable-or-pivotchart
  it("imports Excel's manual item order and writes it back", async () => {
    const find = '<item x="0"/><item h="1" x="1"/><item x="2"/>';
    const { warnings, onWarning: on_warning } = collectWarnings();
    const snapshot = await fromXlsxWorkbook(
      await edited_sample(find, '<item x="2"/><item h="1" x="1"/><item x="0"/>', [TABLE_ONE]),
      { onWarning: on_warning },
    );
    expect(warnings.filter((warning) => warning.part === TABLE_ONE)).toEqual([]);
    const pivot = sheetNamed(snapshot, "Tabelle2").pivots?.[0];
    const order = pivot?.fields?.find((settings) => settings.itemOrder)?.itemOrder ?? [];
    expect(order).toHaveLength(3);
    const ascending = [...order].sort((a, b) =>
      typeof a === "number" && typeof b === "number" ? a - b : String(a).localeCompare(String(b)),
    );
    expect(order).toEqual(ascending.reverse());

    const reopened = await fromXlsxWorkbook(await toXlsxWorkbook(snapshot));
    const again = sheetNamed(reopened, "Tabelle2").pivots?.[0];
    expect(again?.fields?.find((settings) => settings.itemOrder)?.itemOrder).toEqual(order);
  });

  it.each([
    [
      "Show All Items",
      '<pivotField axis="axisRow" showAll="0">',
      '<pivotField axis="axisRow" showAll="1">',
    ],
    [
      "Show All Items by default",
      '<pivotField axis="axisRow" showAll="0">',
      '<pivotField axis="axisRow">',
    ],
  ])(
    "keeps a pivot with %s as an opaque part, with its rendered cells and a warning",
    async (_feature, find, replace) => {
      const sample = await fixture(SAMPLE);
      expect(partText(sample, TABLE_ONE)).toContain(find);
      const { warnings, onWarning: on_warning } = collectWarnings();
      const snapshot = await fromXlsxWorkbook(await edited_sample(find, replace, [TABLE_ONE]), {
        onWarning: on_warning,
      });
      const owner = sheetNamed(snapshot, "Tabelle2");

      expect(owner.pivots).toBeUndefined();
      expect(cell_count(owner)).toBeGreaterThan(0);
      expect(warnings).toContainEqual(
        expect.objectContaining({
          code: "unsupported-feature",
          part: TABLE_ONE,
          sheet: "Tabelle2",
        }),
      );
      expect(snapshot.workbook.xlsxSource?.graphs.map((graph) => graph.target)).toContain(
        TABLE_ONE,
      );
    },
  );

  it("names a kept PivotTable as lost when an edit makes the export drop it, so the save asks first", async () => {
    const snapshot = await fromXlsxWorkbook(
      await edited_sample(ROW_FIELD, ROW_FIELD_SHOWING_ALL, [TABLE_ONE]),
    );
    const owner = sheetNamed(snapshot, "Tabelle2");
    const store = SheetwriteStore.fromSnapshot(snapshot);
    const edit = store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: owner.id, row: 0, col: 0 },
          value: { kind: "literal", value: 1 },
        },
      ],
    });
    expect(edit.status).toBe("applied");
    const { warnings, onWarning: on_warning } = collectWarnings();
    await toXlsxWorkbook(store, { onWarning: on_warning });
    const lost = warnings.filter((warning) => warning.lost !== undefined);
    expect(lost.map((warning) => warning.part)).toEqual([TABLE_ONE]);
    store.dispose();
  });

  it("keeps a saved pivot and its source blocker, and prefers output another application rendered", async () => {
    const pivot = pivot_on({
      id: "blocked",
      name: "Blocked",
      anchor: { row: 2, col: 1 },
      savedOutput: { rows: 2, cols: 2, cells: ["Stale", 10, 20, 30] },
    });
    const blocked = authored([pivot]);
    sheetNamed(blocked, "Report").cells.push(block([[7]], 2, 1));
    const blocked_bytes = await toXlsxWorkbook(blocked);

    const reopened = await fromXlsxWorkbook(blocked_bytes);
    expect(sheetNamed(reopened, "Report").pivots).toEqual([pivot]);
    const store = SheetwriteStore.fromSnapshot(reopened);
    expect(store.getCell({ sheet: "report", row: 2, col: 1 }).resolved).toBe(7);
    expect(store.getPivotResult("report", pivot.id)?.error).toBe("#SPILL!");
    store.dispose();

    // Excel cleared the blocker and refreshed: the report sheet and the
    // pivot location change, the Sheetwrite metadata does not.
    const fresh = { rows: 2, cols: 2, cells: ["Fresh", 1, 2, 3] };
    const refreshed = await toXlsxWorkbook(authored([{ ...pivot, savedOutput: fresh }]));
    const report_part = "xl/worksheets/sheet2.xml";
    expect([...cellTexts(refreshed, report_part).values()]).toContain("Fresh");
    // The refreshed report's texts come after those that the other sheets refer to.
    const texts = partText(blocked_bytes, "xl/sharedStrings.xml");
    const held = texts.split("<si>").length - 1;
    const added = /<si>.*<\/si>/su.exec(partText(refreshed, "xl/sharedStrings.xml"))?.[0] ?? "";
    const merged = editParts(blocked_bytes, {
      [report_part]: partText(refreshed, report_part).replace(
        / t="s"><v>(\d+)/gu,
        (_cell, index) => ` t="s"><v>${Number(index) + held}`,
      ),
      "xl/sharedStrings.xml": texts.replace("</sst>", `${added}</sst>`),
      [TABLE_ONE]: partText(refreshed, TABLE_ONE),
    });
    const report = sheetNamed(await fromXlsxWorkbook(merged), "Report");
    expect(report.pivots).toEqual([{ ...pivot, savedOutput: fresh }]);
    expect(cell_count(report)).toBe(0);
  });

  // Excel's location covers the report body that the export writes as cells,
  // with the offsets of its first header row, data row and data column. The
  // offsets are Excel 16.0.20625's own, saved from the same layouts built in
  // Excel: a one-cell location over written cells shows #SPILL! in Excel.
  it.each([
    ["row labels", pivot_on({}), [1, 1, 1]],
    ["row and column labels", pivot_on({ columns: [1] }), [1, 2, 1]],
    [
      "two values",
      pivot_on({
        values: [
          { field: 2, aggregation: "SUM" },
          { field: 2, aggregation: "COUNT" },
        ],
      }),
      [0, 1, 1],
    ],
    ["two tabular row fields", pivot_on({ rows: [0, 1], layout: "tabular" }), [1, 1, 2]],
  ] as const)(
    "writes the location of a pivot with %s over its output",
    async (_, pivot, offsets) => {
      const store = SheetwriteStore.fromSnapshot(authored([pivot]));
      const result = store.getPivotResult("report", pivot.id);
      expect(result?.status).toBe("ok");
      const saved = await toXlsxWorkbook(store);
      store.dispose();
      const location =
        /<location ref="([A-Z]+\d+(?::[A-Z]+\d+)?)" firstHeaderRow="(\d+)" firstDataRow="(\d+)" firstDataCol="(\d+)"/u.exec(
          partText(saved, TABLE_ONE),
        );
      const last = `${String.fromCharCode(64 + (result?.cols ?? 0))}${result?.rows ?? 0}`;
      expect(location?.slice(1).map((part, index) => (index === 0 ? part : Number(part)))).toEqual([
        `A1:${last}`,
        ...offsets,
      ]);
      // Excel 2010's setting that leaves out the Values row, as Sheetwrite lays the output out.
      expect(partText(saved, TABLE_ONE)).toContain('hideValuesRow="1"');
      expect(packageProblems(saved)).toEqual([]);
    },
  );
});

describe("XLSX pivot value number formats", () => {
  it("writes a value field's number format as its dataField numFmtId", async () => {
    const pivot = pivot_on({
      values: [
        { field: 2, aggregation: "SUM", numberFormat: "$#,##0.00" },
        { field: 2, aggregation: "MAX", numberFormat: "0.00%" },
      ],
    });
    const bytes = await toXlsxWorkbook(authored([pivot]));
    // 0.00% is built-in format 10; the currency code is custom, from 164.
    expect(
      partText(bytes, TABLE_ONE)
        .match(/<dataField [^>]*>/g)
        ?.map((field) => field.match(/numFmtId="(\d+)"/)?.[1]),
    ).toEqual(["164", "10"]);
    expect(partText(bytes, "xl/styles.xml")).toContain(
      '<numFmt numFmtId="164" formatCode="$#,##0.00"/>',
    );
  });

  it("reads a dataField numFmtId from Excel as the value field's number format", async () => {
    const field = '<dataField name="Summe von Field2" fld="1" baseField="0" baseItem="0"';
    const snapshot = await fromXlsxWorkbook(
      await edited_sample(`${field}/>`, `${field} numFmtId="3"/>`),
    );
    // Built-in format 3 is #,##0.
    expect(sheetNamed(snapshot, "Tabelle2").pivots?.[0]?.values).toEqual([
      { field: 1, aggregation: "SUM", name: "Summe von Field2", numberFormat: "#,##0" },
    ]);
  });

  it("round-trips a field's source number format, which Excel records on its cache field and shows its labels in", async () => {
    const snapshot = authored([
      pivot_on({ columns: [2], values: [{ field: 3, aggregation: "COUNTA" }] }),
    ]);
    const units = sheetNamed(snapshot, "Data").columns[2];
    if (units === undefined) throw new Error("the data sheet has a Units column");
    units.numberFormat = "$#,##0.00";

    const bytes = await toXlsxWorkbook(snapshot);
    expect(
      partText(bytes, "xl/pivotCache/pivotCacheDefinition1.xml")
        .match(/<cacheField [^>]*>/g)
        ?.map((field) => field.match(/numFmtId="(\d+)"/)?.[1]),
    ).toEqual(["0", "0", "164", "0"]);

    // The source keeps the format, so the imported pivot labels its columns in it again.
    const reread = await fromXlsxWorkbook(bytes);
    const first_units = cellsOf(reread).find((cell) => cell.row === 1 && cell.col === 2);
    expect(
      shownNumberFormat(first_units?.style ?? null, sheetNamed(reread, "Data").columns[2]),
    ).toBe("$#,##0.00");
    expect(sheetNamed(reread, "Report").pivots?.[0]?.columns).toEqual([2]);
  });
});

const GROUP = PIVOT_GROUP_FIELD_BASE;
const SALES_RANGE = range("sales", 0, 0, 4, 2);

/** Sales on 1/5/2026, 2/10/2026, 3/20/2026 and 7/4/2027, and a report sheet that holds `pivots`. */
function dated(pivots: PivotDefinition[]): WorkbookSnapshot {
  return book(
    [
      sheet("sales", "Sales", [
        ["Date", "Region", "Units"],
        [46027, "East", 3],
        [46063, "West", 5],
        [46101, "East", 2],
        [46572, "North", 7],
      ]),
      sheet("report", "Report", [[null]], { rowCount: 20, pivots }),
    ],
    { activeSheet: "report" },
  );
}

const sales_pivot = (overrides: Partial<PivotDefinition>): PivotDefinition => ({
  id: "sales",
  name: "Sales",
  source: { range: SALES_RANGE },
  anchor: { row: 0, col: 0 },
  rows: [1],
  columns: [],
  values: [{ field: 2, aggregation: "SUM" }],
  ...overrides,
});

/**
 * The sample with `edits` to the cache and the table of its first pivot:
 * hand-built XML in the shape ECMA-376 and [MS-XLSX] give, on a file Excel
 * wrote. Field1 (a, b, c) groups its rows, Field2 its values and Field3
 * (dates in January 2022) its columns.
 */
async function edited_first_pivot(edits: {
  cache?: [find: string, replace: string][];
  table?: [find: string, replace: string][];
}) {
  const apply = (pairs: [string, string][]) => (xml: string) =>
    pairs.reduce((text, [find, replace]) => {
      if (!text.includes(find)) throw new Error(`the sample has no ${find}`);
      return text.replace(find, replace);
    }, xml);
  return editParts(await fixture(SAMPLE), {
    [CACHE_ONE]: apply(edits.cache ?? []),
    [TABLE_ONE]: apply(edits.table ?? []),
  });
}

const JANUARY_FIELD =
  '<pivotField axis="axisCol" numFmtId="16" showAll="0"><items count="4"><item x="0"/><item h="1" x="1"/><item x="2"/><item t="default"/></items></pivotField>';
const MONTH_ITEMS = [
  "&lt;1/1/2022",
  ..."Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" "),
  "&gt;1/4/2022",
];
const items_xml = (count: number) =>
  `<items count="${count + 1}">${Array.from({ length: count }, (_, x) => `<item x="${x}"/>`).join("")}<item t="default"/></items>`;
const X14 = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

describe("XLSX pivot grouping, Show Values As, calculated fields and sorts by value", () => {
  it("doesn't open a filter at (All) whose only year has no rows any more", async () => {
    const pivot = sales_pivot({
      groups: [{ field: 0, dates: { by: "years" } }],
      filters: [{ field: GROUP, only: [2020] }],
    });
    const xml = partText(await toXlsxWorkbook(dated([pivot])), TABLE_ONE);

    const years = /<pivotField axis="axisPage"[^>]*>.*?<\/pivotField>/u.exec(xml)?.[0] ?? "";
    const items = years.match(/<item [^>]*x="\d+"[^>]*>/gu) ?? [];
    expect(items.length).toBeGreaterThan(0);
    expect(items.filter((item) => !item.includes('h="1"'))).toEqual([]);
  });

  it.each<[string, PivotDefinition]>([
    [
      "a date field grouped by months and a years field",
      sales_pivot({
        rows: [GROUP + 1, GROUP],
        groups: [
          { field: 0, name: "Date", dates: { by: "months" } },
          { field: 0, dates: { by: "years", start: 46023, end: 46752 } },
        ],
      }),
    ],
    [
      "day runs, number ranges and a Group Selection with a filter",
      sales_pivot({
        rows: [GROUP + 2],
        columns: [GROUP + 1],
        groups: [
          { field: 0, dates: { by: "days", days: 7, start: 46027 } },
          { field: 2, numbers: { by: 2, start: 0, end: 8 } },
          { field: 1, items: [{ name: "Coasts", items: ["East", "West"] }] },
        ],
        filters: [{ field: GROUP + 2, only: ["Coasts"] }],
      }),
    ],
    [
      "Show Values As with base fields and base items",
      sales_pivot({
        columns: [GROUP],
        groups: [{ field: 0, dates: { by: "quarters" } }],
        values: [
          {
            field: 2,
            aggregation: "SUM",
            showValuesAs: {
              calculation: "differenceFrom",
              baseField: 1,
              baseItem: { item: "West" },
            },
          },
          {
            field: 2,
            aggregation: "SUM",
            showValuesAs: { calculation: "percentOf", baseField: GROUP, baseItem: "previous" },
          },
          {
            field: 2,
            aggregation: "MAX",
            showValuesAs: { calculation: "rankLargestToSmallest", baseField: 1 },
          },
          {
            field: 2,
            aggregation: "SUM",
            showValuesAs: { calculation: "percentOfParentRowTotal" },
          },
          { field: 2, aggregation: "SUM", showValuesAs: { calculation: "percentOfGrandTotal" } },
        ],
      }),
    ],
    [
      "a calculated field",
      sales_pivot({
        calculatedFields: [{ name: "Double units", formula: "=Units * 2" }],
        values: [
          { field: 2, aggregation: "SUM" },
          { field: PIVOT_CALCULATED_FIELD_BASE, aggregation: "SUM" },
        ],
      }),
    ],
    [
      "sorts by value in an item and in the grand total",
      sales_pivot({
        columns: [GROUP],
        groups: [{ field: 0, dates: { by: "years" } }],
        sort: [
          { axis: "rows", field: 1, descending: true, byValue: { value: 0, column: [2026] } },
          { axis: "columns", field: GROUP, descending: false, byValue: { value: 0 } },
        ],
      }),
    ],
  ])("round-trips %s as a native pivot that Excel opens", async (_feature, pivot) => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const saved = await toXlsxWorkbook(dated([pivot]), { onWarning: on_warning });
    expect(warnings).toEqual([]);
    expect(partNames(saved)).toContain(TABLE_ONE);
    expect(packageProblems(saved)).toEqual([]);
    expect(sheetNamed(await fromXlsxWorkbook(saved), "Report").pivots).toEqual([pivot]);
  });

  it("lists a number grouping's items as Excel does", async () => {
    // Units 3, 5, 2, 7 grouped 0 to 8 by 2: Excel 16.0.20625 makes `6-8`
    // the last range and `>8` the item after it.
    const pivot = sales_pivot({
      rows: [GROUP],
      groups: [{ field: 2, numbers: { by: 2, start: 0, end: 8 } }],
    });
    const saved = await toXlsxWorkbook(dated([pivot]));
    expect(partText(saved, "xl/pivotCache/pivotCacheDefinition1.xml")).toContain(
      '<groupItems count="6"><s v="&lt;0"/><s v="0-1"/><s v="2-3"/><s v="4-5"/><s v="6-8"/><s v="&gt;8"/></groupItems>',
    );
  });

  it("links a date field's levels from finer to coarser, as Excel 16.0.20625 opens them unrepaired", async () => {
    const pivot = sales_pivot({
      rows: [GROUP, GROUP + 1],
      groups: [
        { field: 0, dates: { by: "months" } },
        { field: 0, dates: { by: "days" } },
      ],
    });
    const cache = partText(await toXlsxWorkbook(dated([pivot])), CACHE_ONE);
    const parent_of = (name: string) =>
      new RegExp(
        `<cacheField name="${name.replace(/[()]/g, "\\$&")}"[^>]*>(?:<sharedItems[^]*?</sharedItems>|<sharedItems[^>]*/>)?<fieldGroup(?: par="(\\d+)")?`,
      ).exec(cache)?.[1];
    expect([parent_of("Date"), parent_of("Days (Date)"), parent_of("Months (Date)")]).toEqual([
      "4",
      "3",
      undefined,
    ]);
  });

  it("writes a grouped column field in item order, as Excel does under a sort by value", async () => {
    // Excel 16.0.20625 writes its own years field without a sort type. Given
    // `ascending`, it sorts the items again as it opens the file, and the
    // sort by value then reads another year than the one written.
    const pivot = sales_pivot({
      columns: [GROUP],
      groups: [{ field: 0, dates: { by: "years" } }],
      sort: [{ axis: "rows", field: 1, descending: true, byValue: { value: 0, column: [2027] } }],
    });
    const saved = await toXlsxWorkbook(dated([pivot]));
    expect(partText(saved, TABLE_ONE)).toContain('<pivotField axis="axisCol" showAll="0">');
  });

  it("names every value field as Excel does", async () => {
    // Excel 16.0.20625 names a second Sum of Units "Sum of Units2" and a
    // Count Numbers "Count of Units"; a data field without a name shows an
    // empty header.
    const pivot = sales_pivot({
      values: [
        { field: 2, aggregation: "SUM" },
        { field: 2, aggregation: "SUM" },
        { field: 2, aggregation: "COUNT" },
      ],
    });
    const saved = await toXlsxWorkbook(dated([pivot]));
    const table = partText(saved, TABLE_ONE);
    expect(table).toContain('<dataField name="Sum of Units" fld="2"');
    expect(table).toContain('<dataField name="Sum of Units2" fld="2"');
    expect(table).toContain('<dataField name="Count of Units" fld="2" subtotal="countNums"');
    // Excel's own numbering reads back as no name, so captions follow the summary.
    expect(sheetNamed(await fromXlsxWorkbook(saved), "Report").pivots?.[0]?.values).toEqual(
      pivot.values,
    );
  });

  it("writes what a store shows for a pivot without a saved output", async () => {
    const pivot = sales_pivot({});
    const snapshot = dated([pivot]);
    Object.assign(sheetNamed(snapshot, "Report"), { rowCount: 20, columns: columns(4) });
    const store = SheetwriteStore.fromSnapshot(snapshot);
    const saved = await toXlsxWorkbook(store);
    const shown = store.getPivotResult("report", pivot.id);
    store.dispose();

    const values = shown?.cells.filter((value) => value !== null).map(String);
    expect(values).toContain("Grand Total");
    const report = partText(saved, "xl/worksheets/sheet2.xml");
    expect(Array.from(report.matchAll(/<v>([^<]*)<\/v>/gu), ([, value]) => value)).toEqual(
      values ?? [],
    );
  });

  it("writes two pivots of one source on one cache, as Excel does", async () => {
    const by_region = sales_pivot({});
    const by_date = sales_pivot({
      id: "dates",
      name: "Dates",
      anchor: { row: 10, col: 0 },
      rows: [0],
    });
    const saved = await toXlsxWorkbook(dated([by_region, by_date]));
    expect([...partText(saved, "xl/workbook.xml").matchAll(/<pivotCache /g)]).toHaveLength(1);
    for (const table of [1, 2]) {
      expect(partText(saved, `xl/pivotTables/_rels/pivotTable${table}.xml.rels`)).toContain(
        'Target="/xl/pivotCache/pivotCacheDefinition1.xml"',
      );
    }
    const read = sheetNamed(await fromXlsxWorkbook(saved), "Report").pivots ?? [];
    expect(read).toHaveLength(2);
    expect(read).toEqual(expect.arrayContaining([by_region, by_date]));
  });

  it.each<[string, Parameters<typeof edited_first_pivot>[0], Partial<PivotDefinition>]>([
    [
      "Show Values As, Excel 2010's in an x14:dataField",
      {
        table: [
          [
            '<dataFields count="1"><dataField name="Summe von Field2" fld="1" baseField="0" baseItem="0"/>',
            `<dataFields count="2"><dataField name="Anteil" fld="1" showDataAs="percent" baseField="0" baseItem="2"/><dataField name="Rang" fld="1" baseField="2" baseItem="0"><extLst><ext uri="{E15A36E0-9728-4e99-A89B-3F7291B0FE68}" xmlns:x14="${X14}"><x14:dataField pivotShowAs="rankDescending"/></ext></extLst></dataField>`,
          ],
        ],
      },
      {
        values: [
          {
            field: 1,
            aggregation: "SUM",
            name: "Anteil",
            showValuesAs: { calculation: "percentOf", baseField: 0, baseItem: { item: "c" } },
          },
          {
            field: 1,
            aggregation: "SUM",
            name: "Rang",
            showValuesAs: { calculation: "rankLargestToSmallest", baseField: 2 },
          },
        ],
      },
    ],
    [
      "a date field grouped by months and a years field",
      {
        cache: [
          ['<cacheFields count="3">', '<cacheFields count="4">'],
          [
            '<d v="2022-01-03T00:00:00"/></sharedItems></cacheField>',
            `<d v="2022-01-03T00:00:00"/></sharedItems><fieldGroup par="3" base="2"><rangePr groupBy="months" startDate="2022-01-01T00:00:00" endDate="2022-01-04T00:00:00"/><groupItems count="14">${MONTH_ITEMS.map((item) => `<s v="${item}"/>`).join("")}</groupItems></fieldGroup></cacheField><cacheField name="Jahre" numFmtId="0" databaseField="0"><fieldGroup base="2"><rangePr groupBy="years" startDate="2022-01-01T00:00:00" endDate="2022-01-04T00:00:00"/><groupItems count="3"><s v="&lt;1/1/2022"/><s v="2022"/><s v="&gt;1/4/2022"/></groupItems></fieldGroup></cacheField>`,
          ],
        ],
        table: [
          ['<pivotFields count="3">', '<pivotFields count="4">'],
          [
            JANUARY_FIELD,
            `<pivotField axis="axisCol" numFmtId="16" showAll="0">${items_xml(14)}</pivotField><pivotField axis="axisCol" showAll="0">${items_xml(3)}</pivotField>`,
          ],
          [
            '<colFields count="1"><field x="2"/>',
            '<colFields count="2"><field x="3"/><field x="2"/>',
          ],
        ],
      },
      {
        columns: [GROUP + 1, GROUP],
        groups: [
          { field: 2, name: "Field3", dates: { by: "months" } },
          { field: 2, name: "Jahre", dates: { by: "years" } },
        ],
      },
    ],
    [
      "a Group Selection",
      {
        cache: [
          ['<cacheFields count="3">', '<cacheFields count="4">'],
          [
            '<s v="c"/></sharedItems></cacheField>',
            '<s v="c"/></sharedItems><fieldGroup par="3"/></cacheField>',
          ],
          [
            "</cacheFields>",
            '<cacheField name="Field12" numFmtId="0" databaseField="0"><fieldGroup base="0"><discretePr count="3"><x v="1"/><x v="1"/><x v="0"/></discretePr><groupItems count="2"><s v="c"/><s v="Gruppe1"/></groupItems></fieldGroup></cacheField></cacheFields>',
          ],
        ],
        table: [
          ['<pivotFields count="3">', '<pivotFields count="4">'],
          [
            "</pivotFields>",
            `<pivotField axis="axisRow" showAll="0">${items_xml(2)}</pivotField></pivotFields>`,
          ],
          [
            '<rowFields count="1"><field x="0"/>',
            '<rowFields count="2"><field x="3"/><field x="0"/>',
          ],
        ],
      },
      {
        rows: [GROUP, 0],
        groups: [{ field: 0, items: [{ name: "Gruppe1", items: ["a", "b"] }] }],
      },
    ],
    [
      "a calculated field",
      {
        cache: [
          ['<cacheFields count="3">', '<cacheFields count="4">'],
          [
            "</cacheFields>",
            '<cacheField name="Doppelt" numFmtId="0" formula="Field2 *2" databaseField="0"/></cacheFields>',
          ],
        ],
        table: [
          ['<pivotFields count="3">', '<pivotFields count="4">'],
          [
            "</pivotFields>",
            '<pivotField dataField="1" dragToRow="0" dragToCol="0" dragToPage="0" showAll="0" defaultSubtotal="0"/></pivotFields>',
          ],
          [
            '<dataFields count="1"><dataField name="Summe von Field2" fld="1" baseField="0" baseItem="0"/>',
            '<dataFields count="1"><dataField name="Summe von Doppelt" fld="3" baseField="0" baseItem="0"/>',
          ],
        ],
      },
      {
        calculatedFields: [{ name: "Doppelt", formula: "=Field2 *2" }],
        values: [
          { field: PIVOT_CALCULATED_FIELD_BASE, aggregation: "SUM", name: "Summe von Doppelt" },
        ],
      },
    ],
    [
      "a sort by the values of a column item",
      {
        table: [
          [
            `${ROW_FIELD}<items count="4"><item x="0"/><item h="1" x="1"/><item x="2"/><item t="default"/></items></pivotField>`,
            `<pivotField axis="axisRow" showAll="0" sortType="descending"><items count="4"><item x="0"/><item h="1" x="1"/><item x="2"/><item t="default"/></items><autoSortScope><pivotArea dataOnly="0" outline="0" fieldPosition="0"><references count="2"><reference field="4294967294" count="1" selected="0"><x v="0"/></reference><reference field="2" count="1" selected="0"><x v="2"/></reference></references></pivotArea></autoSortScope></pivotField>`,
          ],
        ],
      },
      {
        sort: [
          { axis: "rows", field: 0, descending: true, byValue: { value: 0, column: [JAN_3] } },
        ],
      },
    ],
  ])("reads %s from Excel's XML", async (_feature, edits, expected) => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const snapshot = await fromXlsxWorkbook(await edited_first_pivot(edits), {
      onWarning: on_warning,
    });
    expect(warnings.filter((warning) => warning.message.includes("Pivot"))).toEqual([]);
    expect(sheetNamed(snapshot, "Tabelle2").pivots?.[0]).toMatchObject(expected);
  });
});

describe("XLSX worksheet slicers and timelines", () => {
  it("round-trips a slicer and a timeline as Excel parts, with the timeline's date filter", async () => {
    const pivot = sales_pivot({
      filters: [{ field: 1, only: ["East"] }],
      dateFilters: [{ field: 0, start: 46023, end: 46081 }],
    });
    const slicers: SheetSlicer[] = [
      {
        kind: "slicer",
        id: "region",
        name: "Region",
        anchor: { row: 8, col: 0, offsetX: 0, offsetY: 0, width: 144, height: 192 },
        pivots: ["sales"],
        field: 1,
        columns: 2,
        style: "SlicerStyleDark2",
        descending: true,
      },
      {
        kind: "timeline",
        id: "date",
        name: "Date",
        caption: "Order date",
        anchor: { row: 14, col: 0, offsetX: 0, offsetY: 0, width: 336, height: 144 },
        pivots: ["sales"],
        field: 0,
        level: "quarters",
        showScrollbar: false,
      },
    ];
    const snapshot = dated([pivot]);
    sheetNamed(snapshot, "Report").slicers = slicers;
    const saved = await toXlsxWorkbook(snapshot);
    expect(partText(saved, "xl/slicerCaches/slicerCache1.xml")).toContain(
      '<items count="3"><i x="0" s="1"/><i x="1"/><i x="2"/></items>',
    );
    expect(partText(saved, "xl/timelineCaches/timelineCache2.xml")).toContain(
      '<selection startDate="2026-01-01T00:00:00" endDate="2026-02-28T00:00:00"/>',
    );
    expect(partText(saved, "xl/workbook.xml")).toContain(
      '<definedName name="Slicer_Region">#N/A</definedName>',
    );
    // Excel keeps a pivot's slicers and timelines only when the pivot is newer than Excel 2007's.
    expect(packageProblems(saved)).toEqual([]);
    const report = sheetNamed(await fromXlsxWorkbook(saved), "Report");
    expect(report.pivots).toEqual([pivot]);
    expect(report.slicers).toEqual(slicers);

    const all_but_east = sales_pivot({ filters: [{ field: 1, allBut: ["East"] }] });
    sheetNamed(snapshot, "Report").pivots = [all_but_east];
    const second = await toXlsxWorkbook(snapshot);
    expect(partText(second, "xl/slicerCaches/slicerCache1.xml")).toContain(
      '<items count="3"><i x="0"/><i x="1" s="1"/><i x="2" s="1"/></items>',
    );
    const reopened = sheetNamed(await fromXlsxWorkbook(withoutSidecar(second)), "Report");
    expect(reopened.pivots?.[0]?.filters).toEqual(all_but_east.filters);
  });

  // Excel's sheet holds every row and column, so a slicer may sit below and right of the last
  // cell, as next to a pivot whose output the reader keeps as saved output, not as cells.
  it("reads a slicer and a timeline past the sheet's last cell, without a warning", async () => {
    const pivot = sales_pivot({});
    const snapshot = dated([pivot]);
    const report = sheetNamed(snapshot, "Report");
    report.rowCount = 40;
    report.columns = Array.from({ length: 8 }, (_, index) => ({
      key: `column${index + 1}`,
      header: String.fromCharCode(65 + index),
      width: 75,
    }));
    const at = (row: number, col: number) => ({
      row,
      col,
      offsetX: 0,
      offsetY: 0,
      width: 144,
      height: 192,
    });
    report.slicers = [
      {
        kind: "slicer",
        id: "region",
        name: "Region",
        anchor: at(30, 6),
        pivots: ["sales"],
        field: 1,
      },
      {
        kind: "timeline",
        id: "date",
        name: "Date",
        anchor: at(34, 7),
        pivots: ["sales"],
        field: 0,
      },
    ];
    // Excel's save sizes the sheet by its cells: no row or column definitions reach the slicers.
    const excel_like = editParts(withoutSidecar(await toXlsxWorkbook(snapshot)), {
      "xl/worksheets/sheet2.xml": (xml) =>
        xml
          .replace(/<dimension ref="[^"]*"\/>/u, '<dimension ref="A1"/>')
          .replace(/<cols>.*?<\/cols>/u, ""),
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const read = await fromXlsxWorkbook(excel_like, { onWarning: on_warning });
    const reread = sheetNamed(read, "Report");
    expect(
      reread.slicers?.map((slicer) => [slicer.name, slicer.anchor.row, slicer.anchor.col]),
    ).toEqual([
      ["Region", 30, 6],
      ["Date", 34, 7],
    ]);
    expect(reread.rowCount).toBeGreaterThan(34);
    expect(reread.columns.length).toBeGreaterThan(7);
    expect(
      warnings.filter(
        (warning) => warning.message.includes("slicer") || warning.message.includes("timeline"),
      ),
    ).toEqual([]);
  });
});
