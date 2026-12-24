import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import type { CreateGridOptions, Grid } from "../../packages/core/src/index.js";
import { expect, test } from "./fixtures.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
const ORIGIN = "http://grid-start.test";

declare global {
  interface Window {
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

/** Opens the page with the engine's second file held back until the returned function is called. */
async function open(page: Page): Promise<() => void> {
  const { promise, resolve } = Promise.withResolvers<void>();
  await page.route(`${ORIGIN}/**`, async (route) => {
    const { pathname } = new URL(route.request().url());
    if (pathname.endsWith("/families/rest.wasm")) await promise;
    await route.fulfill({ path: `${ROOT}${pathname.slice(1)}` });
  });
  await page.goto(`${ORIGIN}/test/browser/grid-start/index.html`);
  await page.locator("html[data-loaded]").waitFor();
  return resolve;
}

function sales(numberFormat?: string): CreateGridOptions {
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
            { key: "amount", header: "Amount", width: 100, numberFormat },
          ],
        },
      ],
    },
    data: {
      rowCount: 3,
      columns: { product: ["Notebook", "Pen", "Folder"], amount: [12, 4, 9] },
    },
  };
}

const start = (page: Page, options: CreateGridOptions) =>
  page.evaluate((given) => window.start(given), options);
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
  // Fractions are rare, so their code is in the second file.
  await start(page, sales("# ?/?"));
  await expect(canvas(page)).toHaveCount(0);
  expect(await state(page)).toBe("starting");
  release();

  await expect.poll(() => state(page)).toBe("started");
  expect(await amounts(page)).toEqual([12, 4, 9]);
  await expect(page.locator("#host > p")).toHaveCount(1);
  await expect(canvas(page)).toBeVisible();
  expect(errors).toEqual([]);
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
