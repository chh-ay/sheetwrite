import { beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite, type WorkbookSnapshot } from "@sheetwrite/core";

import { xlsxAddon } from "../src/index.js";
import { sheetwriteWorkbookBackend as backend } from "../src/workbook.js";
import { collectWarnings, editParts, partNames, sheetAt } from "./workbook-fixtures.js";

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
