import { describe, expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

import {
  loadFormulaContractInventory,
  loadFormulaReferenceEntries,
  renderExcelCoveragePage,
  renderFunctionMetadata,
} from "./formula-docs.js";

const ROOT = resolve(import.meta.dir, "..");
const AGREEMENT = { identical: 1, close: 0, different: 0, closeUlps: 4 };

function catalog(names: readonly string[]): unknown {
  return {
    source: "https://support.microsoft.com/en-us/excel/excel-functions-by-category",
    sourceUpdated: "2026-06-25",
    retrievedOn: "2026-10-30",
    families: [
      {
        title: "Selected Excel functions",
        functions: names.map((name) => ({
          name,
          url: `https://support.microsoft.com/en-us/excel/functions/${name.toLowerCase()}-function`,
        })),
      },
    ],
  };
}

describe("function metadata", () => {
  test("holds an explanation of every argument, and fails without one", async () => {
    const [inventory, reference] = await Promise.all([
      loadFormulaContractInventory(ROOT),
      loadFormulaReferenceEntries(ROOT),
    ]);
    const render = (entries: typeof reference) =>
      renderFunctionMetadata(inventory, new Set(), entries);
    expect(() => render(reference)).not.toThrow();

    const { SUMIFS, PMT } = reference;
    if (SUMIFS === undefined || PMT === undefined) throw new Error("the reference is incomplete");
    const { criteria: _, ...explained } = SUMIFS.arguments ?? {};
    expect(() => render({ ...reference, SUMIFS: { ...SUMIFS, arguments: explained } })).toThrow(
      "criteria",
    );
    const { arguments: _all, ...unexplained } = PMT;
    expect(() => render({ ...reference, PMT: unexplained })).toThrow("rate, nper, pv, fv, type");
  });
});

describe("Excel function coverage", () => {
  test("shows availability, compatibility aliases, missing functions and concrete differences", async () => {
    const inventory = await loadFormulaContractInventory(ROOT);
    const page = renderExcelCoveragePage(
      inventory,
      catalog(["SUM", "FORECAST", "REGEXTEST", "CELL", "FORECAST.ETS", "REGISTER.ID", "CUBEVALUE"]),
      AGREEMENT,
    );
    const rows = page.content.split("\n").filter((line) => line.startsWith("| [`"));

    expect(rows).toHaveLength(7);
    expect(rows.find((row) => row.startsWith("| [`SUM`]"))).toContain("| Supported |");
    const forecast = rows.find((row) => row.startsWith("| [`FORECAST`]"));
    expect(forecast).toContain("| Supported |");
    expect(forecast).toContain("Alias of `FORECAST.LINEAR`");
    const regex = rows.find((row) => row.startsWith("| [`REGEXTEST`]"));
    expect(regex).toContain("| Partly supported |");
    const cell = rows.find((row) => row.startsWith("| [`CELL`]"));
    expect(cell).toContain("| Partly supported |");
    expect(cell).toContain("Other info types return #VALUE!");
    const ets = rows.find((row) => row.startsWith("| [`FORECAST.ETS`]"));
    expect(ets).toContain("| Partly supported |");
    expect(rows.find((row) => row.startsWith("| [`REGISTER.ID`]"))).toContain(
      "| Not supported | Not registered.",
    );
    expect(rows.find((row) => row.startsWith("| [`CUBEVALUE`]"))).toContain(
      "| Not supported | Unsupported by design: OLAP cube members",
    );
    expect(page.content).toContain(
      "**2 supported**, **3 partly supported**, and **2 not supported**",
    );
  });

  test("rejects duplicate catalog rows instead of inflating coverage", async () => {
    const inventory = await loadFormulaContractInventory(ROOT);

    expect(() => renderExcelCoveragePage(inventory, catalog(["SUM", "SUM"]), AGREEMENT)).toThrow(
      "duplicate Excel function: SUM",
    );
  });

  test("publishes every catalog name once and explains every partly supported row", async () => {
    const inventory = await loadFormulaContractInventory(ROOT);
    const source = JSON.parse(
      await readFile(resolve(ROOT, "scripts/excel-functions.json"), "utf8"),
    ) as { families: { functions: { name: string }[] }[] };
    const page = renderExcelCoveragePage(inventory, source, AGREEMENT);
    const rows = page.content.split("\n").filter((line) => line.startsWith("| [`"));

    const catalog_names = source.families.flatMap((family) => family.functions.map((f) => f.name));
    expect(rows.map((row) => /^\| \[`([^`]+)`\]/.exec(row)?.[1]).sort()).toEqual(
      catalog_names.sort(),
    );
    for (const row of rows.filter((line) => line.includes("| Partly supported |"))) {
      const notes = row.split(" | ").at(-1) ?? "";
      expect(notes.replace(/\[Reference\]\([^)]+\)/u, "").trim().length).toBeGreaterThan(20);
    }
  });
});
