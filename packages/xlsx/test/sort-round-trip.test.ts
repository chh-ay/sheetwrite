import { beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite, SheetwriteStore, type WorkbookSnapshot } from "@sheetwrite/core";
import { strFromU8, strToU8, unzipSync, zipSync } from "fflate";

import { sheetwriteWorkbookBackend } from "../src/workbook.js";
import { cellTexts, collectWarnings } from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

/** A1:B4 holds a header and three rows: Name/Qty, pear 3, apple 1, fig 2. */
function fruit_snapshot(): WorkbookSnapshot {
  const rows: [string, string | number][] = [
    ["Name", "Qty"],
    ["pear", 3],
    ["apple", 1],
    ["fig", 2],
  ];
  return {
    schemaVersion: 2,
    workbook: { activeSheet: "s1" },
    sheets: [
      {
        id: "s1",
        name: "Fruit",
        order: 0,
        rowCount: rows.length,
        columns: [
          { key: "name", header: "A", width: 80 },
          { key: "qty", header: "B", width: 80 },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: rows.length,
            colCount: 2,
            cells: rows.flatMap(([name, qty], row) => [
              { rowOffset: row, colOffset: 0, value: { kind: "literal" as const, value: name } },
              { rowOffset: row, colOffset: 1, value: { kind: "literal" as const, value: qty } },
            ]),
          },
        ],
      },
    ],
  };
}

async function worksheet_xml(snapshot: WorkbookSnapshot, part = "xl/worksheets/sheet1.xml") {
  const bytes = await sheetwriteWorkbookBackend.toXlsxWorkbook(snapshot);
  const file = unzipSync(bytes)[part];
  if (!file) throw new Error(`${part} is missing`);
  return { bytes, xml: strFromU8(file) };
}

const FILTER_SORT =
  '<sortState ref="A2:B4" caseSensitive="1"><sortCondition ref="B2:B4" descending="1"></sortCondition></sortState>';

/** The fruit with a filter on A1:B4 that holds `sort`, where Excel keeps the sort of a filter. */
async function file_sorted_by_its_filter(sort = FILTER_SORT): Promise<Uint8Array> {
  const source = fruit_snapshot();
  const first_sheet = source.sheets[0];
  if (!first_sheet) throw new Error("the fixture has no sheet");
  first_sheet.autoFilter = {
    range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
  };
  const { bytes, xml } = await worksheet_xml(source);
  const sorted = xml.replace(
    '<autoFilter ref="A1:B4"/>',
    `<autoFilter ref="A1:B4">${sort}</autoFilter>`,
  );
  expect(sorted).not.toBe(xml);
  return zipSync({ ...unzipSync(bytes), "xl/worksheets/sheet1.xml": strToU8(sorted) });
}

/** The text cells of a worksheet in the order the file stores them. */
function stored_texts(bytes: Uint8Array): string[] {
  return [...cellTexts(bytes, "xl/worksheets/sheet1.xml").values()];
}

describe("sort and XLSX round trips", () => {
  it("writes the cells of an in-place sort in their new rows", async () => {
    const store = SheetwriteStore.fromSnapshot(fruit_snapshot());
    store.sortRange(
      { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
      [{ col: 0, ascending: true }],
      { hasHeader: true },
    );
    const { bytes, xml } = await worksheet_xml(store.exportSnapshot());
    expect(stored_texts(bytes)).toEqual(["Name", "Qty", "apple", "fig", "pear"]);
    expect(xml).not.toContain("<sortState");
    store.dispose();
  });

  it("writes the cells of a view sort in source order with a sortState", async () => {
    const store = SheetwriteStore.fromSnapshot(fruit_snapshot());
    store.setViewSort("s1", [{ col: 0, ascending: true }]);

    const { bytes, xml } = await worksheet_xml(store.exportSnapshot());
    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes);

    expect(stored_texts(bytes)).toEqual(["Name", "Qty", "pear", "apple", "fig"]);
    expect(xml).toContain('<sortState ref="A1:B4"><sortCondition ref="A1:A4"/></sortState>');
    expect(imported.sheets[0]?.sortKeys).toEqual([{ col: 0, ascending: true }]);
    expect(imported.sheets[0]?.sortState).toBeUndefined();
    store.dispose();
  });

  it("records an in-place sort of a table body in the table's sortState", async () => {
    const store = SheetwriteStore.fromSnapshot(fruit_snapshot());
    store.applyTransaction({
      patches: [
        {
          op: "addTable",
          table: {
            id: "t1",
            name: "Fruit",
            range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 1 } },
            columns: [
              { id: "name", name: "Name" },
              { id: "qty", name: "Qty" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        },
      ],
    });
    store.sortRange({ sheet: "s1", start: { row: 1, col: 0 }, end: { row: 3, col: 1 } }, [
      { col: 1, ascending: false },
    ]);

    const { bytes, xml } = await worksheet_xml(store.exportSnapshot(), "xl/tables/table1.xml");
    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes);

    expect(xml).toContain(
      '<sortState ref="A2:B4"><sortCondition ref="B2:B4" descending="1"></sortCondition></sortState>',
    );
    expect(imported.sheets[0]?.tables?.[0]?.sortState?.children[0]?.attributes).toEqual({
      ref: "B2:B4",
      descending: "1",
    });
    store.dispose();
  });

  it("keeps an imported worksheet sortState unapplied and writes it back", async () => {
    const source = fruit_snapshot();
    const first_sheet = source.sheets[0];
    if (!first_sheet) throw new Error("the fixture has no sheet");
    first_sheet.sortState = {
      name: "sortState",
      attributes: { ref: "A2:B4" },
      text: "",
      children: [{ name: "sortCondition", attributes: { ref: "B2:B4" }, text: "", children: [] }],
    };
    const { bytes } = await worksheet_xml(source);

    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(bytes);
    const { bytes: written, xml } = await worksheet_xml(imported);

    expect(imported.sheets[0]?.sortKeys).toBeUndefined();
    expect(imported.sheets[0]?.sortState).toEqual(first_sheet.sortState);
    expect(stored_texts(written)).toEqual(["Name", "Qty", "pear", "apple", "fig"]);
    expect(xml).toContain(
      '<sortState ref="A2:B4"><sortCondition ref="B2:B4"></sortCondition></sortState>',
    );
  });

  it("writes the sort of a filter back inside the filter, also after an edit elsewhere", async () => {
    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
      await file_sorted_by_its_filter(),
    );
    const store = SheetwriteStore.fromSnapshot(imported);
    const sheet = imported.workbook.activeSheet;
    const written = async () => (await worksheet_xml(store.exportSnapshot())).xml;
    const filter_and_sort = (ref: string, sort: string) =>
      `<autoFilter ref="${ref}">${sort}</autoFilter>`;

    expect((await written()).match(/<sortState/gu)).toHaveLength(1);
    expect(await written()).toContain(filter_and_sort("A1:B4", FILTER_SORT));

    store.applyTransaction({
      patches: [
        { op: "set", addr: { sheet, row: 2, col: 1 }, value: { kind: "literal", value: 9 } },
      ],
    });
    expect(await written()).toContain(filter_and_sort("A1:B4", FILTER_SORT));

    store.applyTransaction({ patches: [{ op: "addRows", sheet, at: 0, count: 2 }] });
    const moved = FILTER_SORT.replace("A2:B4", "A4:B6").replace("B2:B4", "B4:B6");
    expect(await written()).toContain(filter_and_sort("A3:B6", moved));

    store.applyTransaction({ patches: [{ op: "removeRows", sheet, at: 0, count: 2 }] });
    expect(await written()).toContain(filter_and_sort("A1:B4", FILTER_SORT));
    store.dispose();
  });

  it("keeps a sort beside a filter of the same area beside it", async () => {
    const bytes = await file_sorted_by_its_filter("");
    const parts = unzipSync(bytes);
    const source = strFromU8(parts["xl/worksheets/sheet1.xml"] ?? new Uint8Array());
    const beside = source.replace("</autoFilter>", `</autoFilter>${FILTER_SORT}`);
    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
      zipSync({ ...parts, "xl/worksheets/sheet1.xml": strToU8(beside) }),
    );

    expect((await worksheet_xml(imported)).xml).toContain(
      `<autoFilter ref="A1:B4"/>${FILTER_SORT}`,
    );
  });

  it("leaves a kept sort out, with a warning, when a key isn't in the cells that it sorts", async () => {
    const column_keys = FILTER_SORT;
    const row_keys = column_keys.replace("caseSensitive", "columnSort").replace("B2:B4", "A3:B3");
    for (const [sort, is_kept] of [
      // Excel's own keys may begin with the header.
      [column_keys.replace("B2:B4", "B1:B4"), true],
      [column_keys.replace("A2:B4", "A2:A4"), false],
      [row_keys, true],
      [row_keys.replace("A3:B3", "A1:B1"), false],
    ] as const) {
      const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
        await file_sorted_by_its_filter(sort),
      );
      const { warnings, onWarning: on_warning } = collectWarnings();
      const bytes = await sheetwriteWorkbookBackend.toXlsxWorkbook(imported, {
        onWarning: on_warning,
      });
      const xml = strFromU8(unzipSync(bytes)["xl/worksheets/sheet1.xml"] ?? new Uint8Array());

      expect(xml.includes("<sortState"), sort).toBe(is_kept);
      const about_sorts = warnings.filter(({ message }) => message.includes("sortState"));
      expect(about_sorts, sort).toHaveLength(is_kept ? 0 : 1);
    }
  });

  it("replaces the sort inside a filter with a view sort, without a warning", async () => {
    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
      await file_sorted_by_its_filter(),
    );
    const store = SheetwriteStore.fromSnapshot(imported);
    store.setViewSort(imported.workbook.activeSheet, [{ col: 0, ascending: true }]);
    const { xml } = await worksheet_xml(store.exportSnapshot());

    expect(xml).toContain(
      '<autoFilter ref="A1:B4"/><sortState ref="A1:B4"><sortCondition ref="A1:A4"/></sortState>',
    );
    store.dispose();
  });

  it("warns when a key of a filter's sort can't be read", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const color_without_style = FILTER_SORT.replace("descending", 'sortBy="cellColor" descending');
    const imported = await sheetwriteWorkbookBackend.fromXlsxWorkbook(
      await file_sorted_by_its_filter(color_without_style),
      { onWarning: on_warning },
    );

    const about_sorts = warnings.filter(({ message }) => message.includes("sortState"));
    expect(about_sorts.map(({ code, sheet }) => [code, sheet])).toEqual([
      ["unsupported-feature", "Fruit"],
    ]);
    expect((await worksheet_xml(imported)).xml).toContain('<autoFilter ref="A1:B4"/>');
  });
});
