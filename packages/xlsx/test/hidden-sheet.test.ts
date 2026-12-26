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
    const parts = unzipSync(await file_of_0_8());
    const saved_by_excel = zipSync({
      ...parts,
      "docProps/app.xml": strToU8(
        "<Properties><Application>Microsoft Excel</Application></Properties>",
      ),
    });
    const { warnings, onWarning: on_warning } = collectWarnings();
    const imported = await backend.fromXlsxWorkbook(saved_by_excel, { onWarning: on_warning });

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
