import { fileURLToPath } from "node:url";

import { expect, test } from "./fixtures.js";

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** The page and the built packages, served from the repository through an import map. */
const ORIGIN = "http://shadow-root.test";
const PAGE = `${ORIGIN}/test/browser/shadow-root/index.html`;

test("a grid in a shadow root is styled by core's stylesheet imported as a CSS module", async ({
  page,
}) => {
  const failed: string[] = [];
  page.on("requestfailed", (request) => failed.push(request.url()));
  await page.route(`${ORIGIN}/**`, (route) =>
    route.fulfill({ path: `${ROOT}${new URL(route.request().url()).pathname.slice(1)}` }),
  );
  // The browser records 250 requests, and this page loads every module on its own.
  await page.addInitScript(() => performance.setResourceTimingBufferSize(1_000));
  await page.goto(PAGE);

  const grid = page.locator("sales-grid .sheetwrite").first();
  await expect(grid).toBeVisible();
  // The document has no stylesheet; every rule reaches the grid through adoptedStyleSheets.
  expect(await page.evaluate(() => document.styleSheets.length)).toBe(0);

  // A popup the grid opens lives in the same shadow tree, so the same sheet styles it.
  await grid.click({ button: "right", position: { x: 120, y: 60 } });
  const menu = page.locator("sales-grid .sheetwrite-context-menu").first();
  await expect(menu).toBeVisible();
  for (const [element, part] of [
    [grid, "--sheetwrite-grid-ready"],
    [menu, "--sheetwrite-context-menu-ready"],
  ] as const) {
    expect(
      await element.evaluate((node, name) => getComputedStyle(node).getPropertyValue(name), part),
    ).not.toBe("");
  }
  // Its icons load the icon sheet from styles/, relative to the flat dist/styles.css.
  await expect
    .poll(() =>
      page.evaluate(() =>
        performance
          .getEntriesByType("resource")
          .some((entry) => entry.name.endsWith("/packages/core/styles/icons.svg")),
      ),
    )
    .toBe(true);
  expect(failed).toEqual([]);
});
