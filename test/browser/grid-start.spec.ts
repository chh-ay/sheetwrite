import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import type {
  CellScalar,
  CellValue,
  ColumnCellStyle,
  CreateGridOptions,
  Grid,
} from "../../packages/core/src/index.js";
import { expect, test } from "./fixtures.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const ORIGIN = "http://grid-start.test";

declare global {
  interface Window {
    drawn: string[];
    start(options: CreateGridOptions): void;
    run: {
      state: "starting" | "started" | "failed";
      error: { name: string; code: string } | null;
      changes: (number | string)[];
      grid: Grid | null;
      abort: AbortController;
    };
  }
}

type CellInput = CellScalar | CellValue;

/** The engine's second file and the code of the sheet tabs: values wait for neither. */
const LATE_FILES = /\/families\/rest\.wasm$|sheet-tabs/;

/** Opens the page with {@link LATE_FILES} held back until the returned function is called. */
async function open(page: Page): Promise<() => void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  await page.route(`${ORIGIN}/**`, async (route) => {
    const { pathname } = new URL(route.request().url());
    if (LATE_FILES.test(pathname)) await promise;
    await route.fulfill({ path: `${ROOT}${pathname.slice(1)}` });
  });
  await page.goto(`${ORIGIN}/test/browser/grid-start/index.html`);
  await page.locator("html[data-loaded]").waitFor();
  return resolve;
}

function sales(cellStyle?: ColumnCellStyle, last: CellInput = 9): CreateGridOptions {
  return {
    workbook: {
      activeSheet: "sales",
      sheets: [
        {
          id: "sales",
          name: "Sales",
          rowCount: 20,
          columns: [
            { key: "product", header: "Product", width: 160 },
            { key: "amount", header: "Amount", width: 100, cellStyle },
          ],
        },
      ],
    },
    data: {
      rowCount: 3,
      columns: { product: ["Notebook", "Pen", "Folder"], amount: [12, 4, last] },
    },
  };
}

const start = (page: Page, options: CreateGridOptions) =>
  page.evaluate((given) => window.start(given as CreateGridOptions), options as unknown);
const state = (page: Page) => page.evaluate(() => window.run.state);
const amounts = (page: Page) =>
  page.evaluate(() =>
    [0, 1, 2].map(
      (row) => window.run.grid?.store.getCell({ sheet: "sales", row, col: 1 }).resolved,
    ),
  );
const host = (page: Page) => page.locator("#host");
const canvas = (page: Page) => page.locator("#host canvas").first();

test("the first grid shows before all of the engine is there, and does then what was typed @portability", async ({
  page,
}) => {
  const release = await open(page);
  await start(page, sales());
  await expect(canvas(page)).toBeVisible();
  expect(await state(page)).toBe("starting");

  // B1, where 12 stands: a click, a number and Enter, then a number in B2.
  const box = await canvas(page).boundingBox();
  await page.mouse.click((box?.x ?? 0) + 260, (box?.y ?? 0) + 36);
  await page.keyboard.type("70");
  await page.keyboard.press("Enter");
  await page.keyboard.type("80");
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => window.run.changes)).toEqual([]);

  release();
  await expect.poll(() => state(page)).toBe("started");
  await expect.poll(() => amounts(page)).toEqual([70, 80, 9]);
  // The handlers were attached before anything happened, so none of it is lost.
  const changes = await page.evaluate(() => window.run.changes);
  expect(changes.filter((change) => typeof change === "number")).toEqual([1, 1]);
  expect(changes).toContain("selection while starting");
});

test("a workbook that needs the second file at once starts again, unseen @portability", async ({
  page,
}) => {
  const errors: Error[] = [];
  page.on("pageerror", (error) => errors.push(error));

  const release = await open(page);
  // Patterns are rare, so their code is in the second file.
  await start(page, sales({ fill: { pattern: { style: "lightTrellis" } } }));
  await expect(canvas(page)).toHaveCount(0);
  expect(await state(page)).toBe("starting");
  release();

  await expect.poll(() => state(page)).toBe("started");
  expect(await amounts(page)).toEqual([12, 4, 9]);
  await expect(page.locator("#host > p")).toHaveCount(1);
  await expect(canvas(page)).toBeVisible();
  expect(errors).toEqual([]);
});

/** A formula over ranges, whose code is in the second file, with the wrong result that a file saved. */
const OVER_RANGES = '=SUMPRODUCT((A1:A2="Pen")*B1:B2)';
const drawn = (page: Page) => page.evaluate(() => window.drawn);

test("a formula that needs the second file doesn't hold back the other cells @portability", async ({
  page,
}) => {
  const release = await open(page);
  await start(page, sales(undefined, { kind: "formula", src: OVER_RANGES }));
  await expect.poll(() => drawn(page)).toContain("Notebook");
  expect(await drawn(page)).toContain("12");
  expect(await state(page)).toBe("starting");

  release();
  await expect.poll(() => state(page)).toBe("started");
  expect(await amounts(page)).toEqual([12, 4, 4]);
});

test("no cell shows a number that was calculated without such a formula's result", async ({
  page,
}) => {
  const release = await open(page);
  const literal = (value: CellScalar): CellValue => ({ kind: "literal", value });
  const formula = (src: string): CellValue => ({ kind: "formula", src });
  const sheet = (id: string, order: number, values: CellValue[]) => ({
    id,
    name: id,
    order,
    rowCount: 20,
    columns: [{ key: "a", header: "A", width: 160 }],
    cells: [
      {
        startRow: 0,
        startCol: 0,
        rowCount: values.length,
        colCount: 1,
        cells: values.map((value, rowOffset) => ({
          rowOffset,
          colOffset: 0,
          value,
          // The file saved a result for the waiting formula alone.
          ...(rowOffset === 1 && order === 0 ? { saved: { kind: "literal", value: 777 } } : {}),
        })),
      },
    ],
  });
  await start(page, {
    snapshot: {
      schemaVersion: 2,
      workbook: {
        activeSheet: "first",
        namedRanges: [
          {
            name: "Waiting",
            range: { sheet: "first", start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
          },
        ],
      },
      sheets: [
        sheet("first", 0, [
          literal(5_000),
          formula("=SUMPRODUCT((A1:A1>1)*A1:A1)"),
          formula("=A2*2+100"),
          formula("=SUM(A1:A2)+200"),
          formula("=Waiting+300"),
          formula("=second!A1+400"),
        ]),
        sheet("second", 1, [formula("=first!A2+50")]),
      ],
    },
  });
  await expect.poll(() => drawn(page)).toContain("777");
  expect(await state(page)).toBe("starting");
  // The numbers of the rows are small.
  const numbers = (await drawn(page)).map(Number).filter((value) => value > 20);
  expect([...new Set(numbers)].toSorted((a, b) => a - b)).toEqual([777, 5_000]);

  release();
  await expect.poll(() => state(page)).toBe("started");
  const texts = await page.evaluate(() =>
    [0, 1, 2, 3, 4, 5].map((row) => window.run.grid?.getCellText({ sheet: "first", row, col: 0 })),
  );
  expect(texts).toEqual(["5000", "5000", "10100", "10200", "5300", "5450"]);
  await expect(page.getByRole("tab", { name: "second" })).toBeVisible();
});

test("a start that is given up leaves the element as it was", async ({ page }) => {
  const release = await open(page);
  const before = await host(page).evaluate((element) => element.outerHTML);
  await start(page, sales());
  await expect(canvas(page)).toBeVisible();

  await page.evaluate(() => window.run.abort.abort());
  // At once, so that another grid can start in the element in the same task.
  expect(await host(page).evaluate((element) => element.outerHTML)).toBe(before);
  release();
  await expect.poll(() => state(page)).toBe("failed");
  expect((await page.evaluate(() => window.run.error))?.name).toBe("AbortError");
});

test("a broken document rejects with its reason and leaves the element as it was", async ({
  page,
}) => {
  const release = await open(page);
  const before = await host(page).evaluate((element) => element.outerHTML);
  await start(page, { snapshot: { version: "none" } });
  release();
  await expect.poll(() => state(page)).toBe("failed");
  expect((await page.evaluate(() => window.run.error))?.code).toBe("invalid-snapshot");
  expect(await host(page).evaluate((element) => element.outerHTML)).toBe(before);
});
