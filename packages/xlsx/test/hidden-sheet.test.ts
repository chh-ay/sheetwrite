import { beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite, type WorkbookSnapshot } from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import {
  book,
  collectWarnings,
  editParts,
  partNames,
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
  edits: Readonly<Record<string, (xml: string) => string>> = {},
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
    const table_file = async (): Promise<Uint8Array> =>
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
                  id: "orders",
                  name: "Orders",
                  range: range("s", 0, 0, 1, 2),
                  headerRow: true,
                  totalsRow: false,
                  columns: [
                    { id: "of-region", name: "Region" },
                    { id: "of-amount", name: "Amount" },
                    { id: "of-year", name: "Year" },
                  ],
                },
              ],
            },
          ),
        ]),
      );

    /** The IDs of the table's columns by name, when its file has `columns` as number and name. */
    async function ids_with(columns: readonly (readonly [number, string])[]) {
      const last = String.fromCharCode(64 + columns.length);
      const edited = saved_by_another(await table_file(), {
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
