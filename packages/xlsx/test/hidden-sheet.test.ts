import { beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite, type WorkbookSnapshot } from "@sheetwrite/core";
import { strToU8, unzipSync, zipSync } from "fflate";

import { xlsxAddon } from "../src/index.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import {
  book,
  collectWarnings,
  editParts,
  partNames,
  partText,
  range,
  sheet,
  sheetAt,
} from "./workbook-fixtures.js";

/**
 * The published 0.8.1 wrote it. A2 has a border of width 3, which 0.8 kept only in its hidden sheet.
 * So are the protected range, the dashboard, the headers and languages of the columns, and what XLSX
 * can't say about rules: a checkbox, a list that takes other values too, and one of 40 long names.
 */
const file_of_0_8 = () =>
  Bun.file(new URL("../../../test/fixtures/hidden-sheet-by-0.8.1.xlsx", import.meta.url)).bytes();

/** `bytes` as another program saves them, which writes the hidden sheet in its own way. */
function saved_by_another(
  bytes: Uint8Array,
  edits: Parameters<typeof editParts>[1] = {},
): Uint8Array {
  // The hidden sheet is the last one.
  const hidden = partNames(bytes).filter((name) => /worksheets\/sheet\d+\.xml$/u.test(name)).length;
  const own = '<sheetFormatPr defaultRowHeight="15"/>';
  return editParts(bytes, {
    [`xl/worksheets/sheet${hidden}.xml`]: (xml) => {
      expect(xml).toContain(own);
      return xml.replace(own, '<sheetFormatPr defaultRowHeight="15" customHeight="0"/>');
    },
    ...edits,
  });
}

/** What only the hidden sheet says about columns, locks and the dashboard. */
function expect_the_hidden_sheet(imported: WorkbookSnapshot): void {
  const orders = sheetAt(imported);
  const sums = { sheet: "s", start: { row: 1, col: 1 }, end: { row: 2, col: 1 } };
  expect(
    orders.columns.map(({ key, header, numberLocale }) => [key, header, numberLocale]),
  ).toEqual([
    ["region", "Sales region", undefined],
    ["amount", "Amount", "de-DE"],
    ["done", "Done", undefined],
    ["city", "City", undefined],
  ]);
  expect(orders.protectedRanges).toEqual([
    { id: "sums", label: "Sums", permissionKey: "owner", ranges: [sums] },
  ]);
  expect(imported.sheets[1]).toMatchObject({
    kind: "dashboard",
    dashboard: { items: [{ kind: "slicer", title: "Regions", selected: ["North"] }] },
  });
}

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

describe("the hidden sheet of an XLSX file", () => {
  it("is read when 0.8 kept a border there", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(await file_of_0_8(), {
      onWarning: on_warning,
    });

    expect_the_hidden_sheet(imported);
    expect(warnings).toEqual([
      {
        code: "format-loss",
        message: "Conditional formats with a number format, saved by Sheetwrite 0.8, lost it: 1",
        sheet: "Orders",
      },
    ]);
  });

  // Made by 0.8.1 as well: a locked header, four pivots with a filter, and a dashboard with two slicers.
  it("keeps the locks, pivot filters and slicers that 0.8 kept there", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const file = new URL("../../../test/fixtures/pivot-filters-by-0.8.1.xlsx", import.meta.url);
    const imported = await backend.fromXlsxWorkbook(await Bun.file(file).bytes(), {
      onWarning: on_warning,
    });

    const [data, report, board] = imported.sheets;
    expect(data?.protectedRanges).toMatchObject([{ id: "lock" }]);
    // 0.8 kept these two only in its hidden sheet. Excel has no filter without any item.
    const filters_of = (id: string) => report?.pivots?.find((pivot) => pivot.id === id)?.filters;
    expect(filters_of("hidden")).toEqual([{ field: 1, only: ["Pen"] }]);
    expect(filters_of("none")).toEqual([{ field: 1 }]);
    expect(filters_of("some")).toEqual([{ field: 1, only: ["Pen"] }]);
    expect(board?.dashboard?.items).toMatchObject([{ id: "s1" }, { id: "s2", selected: ["Pen"] }]);
    expect(board?.dashboard?.items[0]).not.toHaveProperty("selected");
    const about_empty =
      "PivotTables and slicers whose filter kept no item, saved by Sheetwrite 0.8";
    expect(warnings.filter(({ message }) => message.startsWith(about_empty))).toMatchObject([
      { sheet: "Report", message: `${about_empty}, show all items now: 1` },
      { sheet: "Board", message: `${about_empty}, show all items now: 1` },
    ]);
  });

  it("gives rules back what a file has no word for, also after another save", async () => {
    const imported = await backend.fromXlsxWorkbook(await file_of_0_8());
    const again = await backend.fromXlsxWorkbook(await backend.toXlsxWorkbook(imported));

    for (const snapshot of [imported, again]) {
      const rules = new Map(
        sheetAt(snapshot).validationRules?.map(({ id, ...rule }) => [id, rule]),
      );
      expect([...rules.keys()].sort()).toEqual(["cities", "done", "regions"]);
      expect(rules.get("done")).toMatchObject({
        condition: { kind: "checkbox" },
        policy: "reject",
      });
      expect(rules.get("regions")).toMatchObject({
        condition: { kind: "list", values: ["North", "South"], allowCustom: true },
        policy: "warn",
      });
      expect(rules.get("cities")?.condition).toHaveProperty("values.39", "Long city name 40");
    }
  });

  it("opens a file whose cells end before a rule and a lock that only the hidden sheet has", async () => {
    const cities = Array.from({ length: 40 }, (_, at) => `Long city name ${at + 1}`);
    const area = range("s", 1, 0, 999, 0);
    const written = await backend.toXlsxWorkbook(
      book([
        sheet("s", "Orders", [["City"], ["Long city name 1"]], {
          rowCount: 1_000,
          validationRules: [
            {
              id: "cities",
              range: area,
              condition: { kind: "list", values: cities },
              policy: "reject",
            },
          ],
          protectedRanges: [{ id: "lock", ranges: [area] }],
        }),
      ]),
    );
    // As a program writes it that counts only the rows with cells.
    const shorter = editParts(written, {
      "xl/worksheets/sheet1.xml": (xml) =>
        xml.replace(/<dimension ref="[^"]*"/u, '<dimension ref="A1:A2"'),
    });

    const orders = sheetAt(await backend.fromXlsxWorkbook(shorter));
    expect(orders.validationRules).toMatchObject([{ id: "cities", range: area }]);
    expect(orders.protectedRanges).toEqual([{ id: "lock", ranges: [area] }]);
    expect(orders.rowCount).toBe(1_000);
  });

  it("leaves out rules that only it has when another program has saved the file", async () => {
    // That program may have moved the cells, and nothing in the file says where to.
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(saved_by_another(await file_of_0_8()), {
      onWarning: on_warning,
    });

    expect(
      sheetAt(imported)
        .validationRules?.map(({ id }) => id)
        .sort(),
    ).toEqual(["done", "regions"]);
    expect(warnings.filter(({ code }) => code === "validation-loss")).toEqual([
      {
        code: "validation-loss",
        message: expect.stringContaining('"cities" (D2:D3)'),
        sheet: "Orders",
      },
    ]);
  });

  it("keeps locks after another program's save, and always says to check them", async () => {
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(saved_by_another(await file_of_0_8()), {
      onWarning: on_warning,
    });

    expect_the_hidden_sheet(imported);
    expect(warnings.filter(({ lost }) => lost !== undefined)).toEqual([
      {
        code: "invalid-metadata",
        message: expect.stringContaining("Orders: Sums (B2:B3)"),
        lost: expect.stringContaining("Orders: Sums (B2:B3)"),
      },
    ]);
  });

  it("names the locks of a sheet that was renamed and moved, as nothing finds it", async () => {
    const written = await backend.toXlsxWorkbook(
      book([
        sheet("a", "First", [["x"]]),
        sheet("b", "Second", [["y"]], {
          protectedRanges: [{ id: "lock", label: "Prices", ranges: [range("b", 0, 0)] }],
        }),
      ]),
    );
    const moved = saved_by_another(written, {
      "xl/workbook.xml": (xml) => {
        const [first = "", second = ""] = xml.match(/<sheet [^>]*>/gu) ?? [];
        return xml.replace(`${first}${second}`, `${second.replace("Second", "Third")}${first}`);
      },
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(moved, { onWarning: on_warning });

    expect(imported.sheets.map(({ name }) => name)).toEqual(["Third", "First"]);
    expect(warnings.map(({ lost }) => lost)).toEqual(["Protection: Second: Prices (A1:A1)"]);
  });

  it("doesn't take a new sheet for a deleted one whose ID its name would give", async () => {
    const written = await backend.toXlsxWorkbook(
      book([
        sheet("main", "Main", [["x"]]),
        sheet("sheet2", "Second", [["y"]], {
          protectedRanges: [{ id: "lock", label: "Prices", ranges: [range("sheet2", 0, 0)] }],
        }),
      ]),
    );
    const changed = saved_by_another(written, {
      "xl/workbook.xml": (xml) => {
        const [first = "", second = ""] = xml.match(/<sheet [^>]*>/gu) ?? [];
        return xml.replace(`${first}${second}`, `${second.replace("Second", "Sheet2")}${first}`);
      },
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(changed, { onWarning: on_warning });

    expect(imported.sheets.map(({ id, name }) => [name, id])).toEqual([
      ["Sheet2", expect.not.stringMatching(/^sheet2$/u)],
      ["Main", "main"],
    ]);
    expect(warnings.map(({ lost }) => lost)).toEqual(["Protection: Second: Prices (A1:A1)"]);
  });

  it("is Sheetwrite's own again when Sheetwrite saves a file of another program", async () => {
    const by_libreoffice = await Bun.file(
      new URL("fixtures/libreoffice-metadata.xlsx", import.meta.url),
    ).bytes();
    let workbook = await backend.fromXlsxWorkbook(by_libreoffice);
    const cities = Array.from({ length: 40 }, (_, at) => `Long city name ${at + 1}`);
    const first = sheetAt(workbook);
    first.validationRules = [
      {
        id: "cities",
        range: range(first.id, 0, 0),
        condition: { kind: "list", values: cities },
        policy: "reject",
      },
    ];
    for (let save = 0; save < 3; save++) {
      const { warnings, onWarning: on_warning } = collectWarnings();
      const file = await backend.toXlsxWorkbook(workbook);
      workbook = await backend.fromXlsxWorkbook(file, { onWarning: on_warning });

      expect(sheetAt(workbook).validationRules?.map(({ id }) => id)).toEqual(["cities"]);
      const losses = warnings.filter(
        ({ code, lost }) => code === "validation-loss" || lost !== undefined,
      );
      expect(losses).toEqual([]);
    }
  });

  it("doesn't bring back what somebody has deleted in another program", async () => {
    const written = await backend.toXlsxWorkbook(
      book([
        sheet("s", "Orders", [["Region"], ["North"], ["South"]], {
          notes: [{ addr: { sheet: "s", row: 1, col: 0 }, text: "check" }],
          hyperlinks: [
            {
              id: "site",
              ranges: [range("s", 2, 0)],
              target: { kind: "external", url: "https://example.com/" },
            },
          ],
          conditionalFormats: [
            {
              range: range("s", 1, 0, 2, 0),
              when: { kind: "contains", text: "North" },
              style: { fill: { solid: "#FFDD00" } },
            },
          ],
          rowGroups: [{ start: 1, end: 2, collapsed: false }],
        }),
      ]),
    );
    const kept = sheetAt(await backend.fromXlsxWorkbook(saved_by_another(written)));
    expect(
      [kept.notes, kept.hyperlinks, kept.conditionalFormats, kept.rowGroups].map(
        (list) => list?.length,
      ),
    ).toEqual([1, 1, 1, 1]);

    const emptied = saved_by_another(written, {
      "xl/worksheets/sheet1.xml": (xml) =>
        xml
          .replace(/<conditionalFormatting.*<\/conditionalFormatting>/su, "")
          .replace(/<hyperlinks>.*<\/hyperlinks>/su, "")
          .replace(/<legacyDrawing [^>]*>/u, "")
          .replaceAll(/ outlineLevel(?:Row)?="\d"/gu, ""),
      "xl/worksheets/_rels/sheet1.xml.rels": (xml) => xml.replaceAll(/<Relationship [^>]*>/gu, ""),
    });
    const orders = sheetAt(await backend.fromXlsxWorkbook(emptied));
    expect([
      orders.notes ?? [],
      orders.hyperlinks ?? [],
      orders.conditionalFormats ?? [],
      orders.rowGroups ?? [],
    ]).toEqual([[], [], [], []]);
  });

  describe("after changes to a table in another program", () => {
    const table_file = async (table_id = "orders", amount_id = "of-amount"): Promise<Uint8Array> =>
      backend.toXlsxWorkbook(
        book([
          sheet(
            "s",
            "Orders",
            [
              ["Region", "Amount", "Year"],
              ["North", 5, 2025],
            ],
            {
              tables: [
                {
                  id: table_id,
                  name: "Orders",
                  range: range("s", 0, 0, 1, 2),
                  headerRow: true,
                  totalsRow: false,
                  columns: [
                    { id: "of-region", name: "Region" },
                    { id: amount_id, name: "Amount" },
                    { id: "of-year", name: "Year" },
                  ],
                },
              ],
            },
          ),
        ]),
      );

    /** The IDs of the table's columns by name, when its file has `columns` as number and name. */
    async function ids_with(columns: readonly (readonly [number, string])[], amount_id?: string) {
      const last = String.fromCharCode(64 + columns.length);
      const headers = columns.map(
        ([, name], index) =>
          `<c r="${String.fromCharCode(65 + index)}1" t="inlineStr"><is><t>${name}</t></is></c>`,
      );
      const edited = saved_by_another(await table_file(undefined, amount_id), {
        "xl/worksheets/sheet1.xml": (xml) =>
          xml.replace(/<row r="1".*?<\/row>/su, `<row r="1">${headers.join("")}</row>`),
        "xl/tables/table1.xml": (xml) =>
          xml
            .replaceAll("A1:C2", `A1:${last}2`)
            .replace(
              /<tableColumns.*<\/tableColumns>/su,
              `<tableColumns count="${columns.length}">${columns.map(([id, name]) => `<tableColumn id="${id}" name="${name}"/>`).join("")}</tableColumns>`,
            ),
      });
      const [table] = sheetAt(await backend.fromXlsxWorkbook(edited)).tables ?? [];
      return Object.fromEntries((table?.columns ?? []).map(({ id, name }) => [name, id]));
    }

    it("gives each column its own ID, wherever it is now", async () => {
      expect(
        await ids_with([
          [4, "New"],
          [3, "Year"],
          [1, "Region"],
          [2, "Amount"],
        ]),
      ).toEqual({
        New: "xlsx-table-1-column-4",
        Year: "of-year",
        Region: "of-region",
        Amount: "of-amount",
      });
    });

    it("gives a new column its own ID when Excel gives it the number of a deleted one", async () => {
      // Recorded in Excel: Year deleted, saved, opened, Total added.
      const ids = await ids_with([
        [1, "Region"],
        [2, "Amount"],
        [3, "Total"],
      ]);
      expect(ids).toEqual({
        Region: "of-region",
        Amount: "of-amount",
        Total: "xlsx-table-1-column-3",
      });
    });

    it("names a relationship whose column it can't find any more", async () => {
      const table = (id: string, name: string, columns: Record<string, string>) => ({
        id,
        name,
        range: range(id, 0, 0, 1, 1),
        headerRow: true,
        totalsRow: false,
        columns: Object.entries(columns).map(([key, column]) => ({
          id: `${id}-${key}`,
          name: column,
        })),
      });
      const written_with = (customer: string) =>
        backend.toXlsxWorkbook(
          book(
            [
              sheet(
                "orders",
                "Orders",
                [
                  ["Amount", customer],
                  [5, 1],
                ],
                {
                  tables: [table("orders", "Orders", { Amount: "Amount", Customer: customer })],
                },
              ),
              sheet(
                "people",
                "People",
                [
                  ["Id", "Name"],
                  [1, "Ann"],
                ],
                {
                  tables: [table("people", "People", { Id: "Id", Name: "Name" })],
                },
              ),
            ],
            {
              dataModel: {
                relationships: [
                  {
                    id: "who",
                    from: { table: "orders", column: "orders-Customer" },
                    to: { table: "people", column: "people-Id" },
                  },
                ],
              },
            },
          ),
        );
      const written = await written_with("Customer");
      const by_excel_part = unzipSync(await written_with("Buyer"))["xl/model/item.data"];
      const renamed = (xml: string): string => xml.replace('name="Customer"', 'name="Buyer"');
      const read = async (workbook: (xml: string) => string, model = {}) => {
        const { warnings, onWarning: on_warning } = collectWarnings();
        const imported = await backend.fromXlsxWorkbook(
          saved_by_another(written, {
            "xl/tables/table1.xml": renamed,
            "xl/workbook.xml": workbook,
            ...model,
          }),
          { onWarning: on_warning },
        );
        const lost = warnings.flatMap((warning) => warning.lost ?? []);
        return { relationships: imported.workbook.dataModel?.relationships ?? [], lost };
      };

      // Excel writes the new name into its own model, too.
      const by_excel = await read(
        (xml) => xml.replace('fromColumn="Customer"', 'fromColumn="Buyer"'),
        { "xl/model/item.data": by_excel_part ?? new Uint8Array() },
      );
      expect(by_excel.relationships).toMatchObject([
        { from: { table: "orders" }, to: { column: "people-Id" } },
      ]);
      expect(by_excel.lost).toEqual([]);

      const without_model = await read((xml) => xml.replace(/<extLst>.*<\/extLst>/su, ""));
      expect(without_model.relationships).toEqual([]);
      expect(without_model.lost).toEqual(["Relationships: Orders[Customer] to People[Id]"]);
    });

    it("knows a renamed column by the number that Excel keeps", async () => {
      expect(
        await ids_with([
          [4, "New"],
          [1, "Region"],
          [2, "Sum"],
          [3, "Year"],
        ]),
      ).toEqual({
        New: "xlsx-table-1-column-4",
        Region: "of-region",
        Sum: "of-amount",
        Year: "of-year",
      });
    });

    it("gives a new column no ID that a deleted one had", async () => {
      const ids = await ids_with(
        [
          [1, "Region"],
          [3, "Year"],
          [4, "New"],
        ],
        "xlsx-table-1-column-4",
      );
      expect(ids).toMatchObject({ Region: "of-region", Year: "of-year" });
      expect(ids.New).not.toBe("xlsx-table-1-column-4");
    });

    it("opens a file with a new table that has the number of a saved one", async () => {
      // As a table is called that came from Excel with number 2, and that Sheetwrite writes as 1.
      const written = await table_file("xlsx-table-2");
      const part = partText(written, "xl/tables/table1.xml");
      const added = part
        .replace(/ id="1"/u, ' id="2"')
        .replaceAll(/(name|displayName)="Orders"/giu, '$1="Added"')
        .replaceAll("A1:C2", "E1:G2");
      const parts = editParts(saved_by_another(written), {
        "[Content_Types].xml": (xml) =>
          xml.replace(
            /<Override [^>]*table1\.xml"[^>]*>/u,
            (one) => one + one.replace("table1", "table2"),
          ),
        "xl/worksheets/_rels/sheet1.xml.rels": (xml) =>
          xml.replace(
            /<Relationship [^>]*table1\.xml"[^>]*>/u,
            (one) => one + one.replace("table1", "table2").replace(/Id="[^"]*"/u, 'Id="rIdAdded"'),
          ),
        "xl/worksheets/sheet1.xml": (xml) =>
          xml.replace(/<tableParts.*<\/tableParts>/su, (all) =>
            all
              .replace('count="1"', 'count="2"')
              .replace("</tableParts>", '<tablePart r:id="rIdAdded"/></tableParts>'),
          ),
      });
      const with_two = zipSync({
        ...unzipSync(parts),
        "xl/tables/table2.xml": strToU8(added),
      });

      const { tables = [] } = sheetAt(await backend.fromXlsxWorkbook(with_two));
      expect(tables.map(({ name }) => name)).toEqual(["Orders", "Added"]);
      expect(tables[0]?.id).toBe("xlsx-table-2");
      expect(tables[1]?.id).not.toBe("xlsx-table-2");
    });

    it("gives no column another one's ID when the program has numbered them anew", async () => {
      const ids = await ids_with([
        [1, "New"],
        [2, "Sum"],
        [3, "Region"],
        [4, "Year"],
      ]);
      expect(ids).toMatchObject({ Region: "of-region", Year: "of-year" });
      expect(Object.values(ids)).not.toContain("of-amount");
    });
  });

  it("doesn't bring back rules that somebody has deleted from the file", async () => {
    const without_rules = editParts(await file_of_0_8(), {
      "xl/worksheets/sheet1.xml": (xml) =>
        xml.replace(/<dataValidations.*<\/dataValidations>/su, ""),
    });

    const imported = await backend.fromXlsxWorkbook(without_rules);
    expect(sheetAt(imported).validationRules?.map(({ id }) => id)).toEqual(["cities"]);
  });

  it("loses only the entry that can't be read, and names it", async () => {
    const written = await file_of_0_8();
    let broken = 0;
    // The quotes are escaped in the part's text.
    const break_policy = (text: string): string =>
      text.replaceAll(/((?:"|&quot;)policy(?:"|&quot;):(?:"|&quot;))warn/gu, (_, start) => {
        broken++;
        return `${start}sometimes`;
      });
    const texts = partNames(written).filter((name) =>
      /worksheets\/sheet|sharedStrings/u.test(name),
    );
    const edited = editParts(
      written,
      Object.fromEntries(texts.map((name) => [name, break_policy])),
    );
    expect(broken).toBe(1);

    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(edited, { onWarning: on_warning });

    expect_the_hidden_sheet(imported);
    expect(warnings.filter(({ code }) => code === "invalid-metadata")).toEqual([
      {
        code: "invalid-metadata",
        message: expect.stringContaining('validation rule "regions" (A2:A3)'),
        sheet: "Orders",
      },
    ]);
    // The file itself still has the rule, without what only the hidden sheet knew.
    expect(sheetAt(imported).validationRules?.map(({ condition }) => condition.kind)).toEqual(
      expect.arrayContaining(["checkbox", "list"]),
    );
  });
});
