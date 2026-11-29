import { fileURLToPath } from "node:url";

import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

// The name box and formula bar are public pieces (`@sheetwrite/core/shell`)
// that hosts mount in their own markup, with no `.sheetwrite-shell` around
// them. Core's stylesheets alone must keep them one control high and one line.

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** Served from the repository: ES modules and the engine's WASM need http, not file://. */
const ORIGIN = "http://formula-controls.test";
/** The control height under a fine pointer at the default 13 px text. */
const CONTROL_HEIGHT_PX = 32;
/** shell.css sizes the name box to 2.25 control heights. */
const NAME_BOX_WIDTH_PX = 2.25 * CONTROL_HEIGHT_PX;
/** Longer than the field is wide, so a wrapping field would grow a line. */
const LONG_FORMULA = `=SUM(${Array.from({ length: 40 }, (_, index) => `A${index + 1}`).join(",")})`;

/** A host page that mounts the grid, then the name box and formula bar in a plain row. */
const HOST_PAGE = `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <link rel="stylesheet" href="/packages/core/styles.css" />
    <link rel="stylesheet" href="/packages/core/shell.css" />
    <script type="importmap">
      {
        "imports": {
          "@sheetwrite/wasm": "/packages/wasm/loader-browser.mjs",
          "fflate": "/packages/core/node_modules/fflate/esm/browser.js"
        }
      }
    </script>
    <style>
      body { margin: 0; font: 13px system-ui, sans-serif; }
      #row { display: flex; align-items: center; gap: 8px; width: 600px; padding: 4px; }
      #grid { width: 600px; height: 200px; }
    </style>
  </head>
  <body>
    <div id="row"></div>
    <div id="grid"></div>
    <script type="module">
      import { createGrid, initSheetwrite } from "/packages/core/dist/index.js";
      import { createFormulaBar, createNameBox } from "/packages/core/dist/shell.js";

      await initSheetwrite();
      const row = document.getElementById("row");
      const grid = createGrid(document.getElementById("grid"), {
        workbook: {
          activeSheet: "sheet1",
          sheets: [{
            id: "sheet1", name: "Sheet1", rowCount: 2,
            columns: [{ key: "item", header: "Item", type: "text", width: 140 }],
          }],
        },
        data: { rowCount: 2, columns: { item: ["Widget", "Gadget"] } },
      });
      createNameBox(row, grid);
      createFormulaBar(row, grid);
      document.body.dataset.mounted = "true";
    </script>
  </body>
</html>`;

interface FieldLook {
  readonly width: number;
  readonly height: number;
  readonly resize: string;
}

/** The rendered box and resize of the field that matches `selector`. */
function field_look(page: Page, selector: string): Promise<FieldLook> {
  return page.locator(selector).evaluate((field) => {
    const box = field.getBoundingClientRect();
    return { width: box.width, height: box.height, resize: getComputedStyle(field).resize };
  });
}

test("the name box and formula bar keep their one-line size outside the shell", async ({
  page,
}) => {
  await page.route(`${ORIGIN}/**`, (route) => {
    const { pathname } = new URL(route.request().url());
    if (pathname === "/") return route.fulfill({ contentType: "text/html", body: HOST_PAGE });
    return route.fulfill({ path: `${ROOT}${pathname.slice(1)}` });
  });
  await page.goto(`${ORIGIN}/`);
  await expect(page.locator("body[data-mounted]")).toBeAttached();
  expect(await page.locator(".sheetwrite-shell").count()).toBe(0);

  const name_box = await field_look(page, ".sheetwrite-shell-namebox");
  expect(name_box.width).toBeCloseTo(NAME_BOX_WIDTH_PX, 0);
  expect(name_box.height).toBeCloseTo(CONTROL_HEIGHT_PX, 0);

  const formula = page.locator(".sheetwrite-shell-formula");
  expect(await field_look(page, ".sheetwrite-shell-formula")).toEqual({
    width: expect.any(Number),
    height: CONTROL_HEIGHT_PX,
    resize: "none",
  });

  // One line of text stays one line, however long, as inside the shell.
  await formula.fill(LONG_FORMULA);
  expect((await field_look(page, ".sheetwrite-shell-formula")).height).toBe(CONTROL_HEIGHT_PX);
});
