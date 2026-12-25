// What the specs of a page's first start share: the page, and a small sheet.
import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import type * as Core from "../../../packages/core/src/index.js";
import type {
  CellScalar,
  CellValue,
  ColumnCellStyle,
  CreateGridOptions,
  Grid,
} from "../../../packages/core/src/index.js";

const ROOT = fileURLToPath(new URL("../../../", import.meta.url));
/** A name under `localhost` counts as secure, so the page has a clipboard. */
export const ORIGIN = "http://grid-start.localhost";

declare global {
  interface Window {
    core: typeof Core;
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

/** The engine's second file and the code of the sheet tabs: values wait for neither. */
const LATE_FILES = /\/families\/rest\.wasm$|sheet-tabs/;

/** Opens the page with {@link LATE_FILES} held back until the returned function is called. */
export async function open(page: Page): Promise<() => void> {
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

/** Three products with their amounts; `last` is the third amount. */
export function sales(
  cellStyle?: ColumnCellStyle,
  last: CellScalar | CellValue = 9,
): CreateGridOptions {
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

export const start = (page: Page, options: CreateGridOptions) =>
  page.evaluate((given) => window.start(given as CreateGridOptions), options as unknown);
export const state = (page: Page) => page.evaluate(() => window.run.state);
export const canvas = (page: Page) => page.locator("#host canvas").first();
