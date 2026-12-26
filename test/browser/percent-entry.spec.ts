import { fileURLToPath } from "node:url";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

declare global {
  var percentGrid: Grid | undefined;
  /** Puts a new grid in the place of the last one. */
  var startGrid: ((numberFormat: string, numberLocale: string) => Promise<void>) | undefined;
}

const ROOT = fileURLToPath(new URL("../../", import.meta.url));
/** The page and the built packages, served from the repository through an import map. */
const ORIGIN = "http://percent-entry.test";
const PAGE = `<!doctype html>
<link rel="stylesheet" href="/packages/core/dist/styles.css" />
<script type="importmap">{ "imports": {
  "@sheetwrite/core": "/packages/core/dist/index.js",
  "@sheetwrite/wasm": "/packages/wasm/loader-browser.mjs",
  "fflate": "/packages/core/node_modules/fflate/esm/browser.js"
} }</script>
<div id="grid" style="height: 300px"></div>
<script type="module">
  import { createGrid } from "@sheetwrite/core";
  globalThis.startGrid = async (numberFormat, numberLocale) => {
    globalThis.percentGrid?.destroy();
    const column = { key: "a", header: "A", width: 120, numberFormat, numberLocale };
    globalThis.percentGrid = await createGrid(document.querySelector("#grid"), {
      workbook: { activeSheet: "s", sheets: [{ id: "s", name: "S", rowCount: 5, columns: [column] }] },
      data: { rowCount: 5, columns: { a: [null, 0.25] } },
    });
  };
</script>`;

interface TypedCell {
  readonly keys: string | readonly string[];
  /** What the editor shows before Enter. */
  readonly editor: string;
  readonly stored: number | string;
  readonly format?: string;
  readonly locale?: string;
  /** 0 is empty, 1 holds 25%. */
  readonly row?: 0 | 1;
}

/** What Excel 16.0 stored for these keys, automatic percent entry on. */
const TYPED: readonly TypedCell[] = [
  { keys: "7", editor: "7%", stored: 0.07 },
  { keys: "7", editor: "7%", stored: 0.07, row: 1 },
  { keys: "0.5", editor: "0.5%", stored: 0.005 },
  { keys: "-7", editor: "-7%", stored: -0.07 },
  { keys: "7%", editor: "7%", stored: 0.07 },
  { keys: "1/2", editor: "1/2%", stored: 0.005 },
  { keys: "-1/2", editor: "-1/2%", stored: -0.005 },
  { keys: "7,5", editor: "7,5%", stored: 0.075, locale: "de-DE" },
  { keys: ".5", editor: ".5", stored: 0.5 },
  { keys: "(7)", editor: "(7)", stored: -7 },
  { keys: "=7", editor: "=7", stored: 7 },
  { keys: "abc", editor: "abc", stored: "abc" },
  { keys: ["7", "Backspace"], editor: "%", stored: "%" },
  { keys: ["7", "Backspace", "5"], editor: "5%", stored: 0.05 },
  { keys: "7", editor: "7%", stored: 0.07, format: "0;-0%" },
  { keys: "7", editor: "7", stored: 7, format: '0" %"' },
  // Opened, not typed over.
  { keys: ["Backspace", "7"], editor: "7", stored: 7 },
  { keys: ["F2", "7"], editor: "7", stored: 7 },
  { keys: ["F2"], editor: "25%", stored: 0.25, row: 1 },
];

test("a digit typed over a percent cell brings the sign, as in Excel @portability", async ({
  page,
}) => {
  await page.route(`${ORIGIN}/**`, (route) => {
    const { pathname } = new URL(route.request().url());
    return pathname === "/"
      ? route.fulfill({ contentType: "text/html", body: PAGE })
      : route.fulfill({ path: `${ROOT}${pathname.slice(1)}` });
  });
  await page.goto(ORIGIN);
  await page.waitForFunction(() => globalThis.startGrid !== undefined);
  const editor = page.locator(".sheetwrite-editor");

  for (const { keys, editor: shown, stored, format = "0%", locale = "en-US", row = 0 } of TYPED) {
    const name = `${[...keys].join(" ")} in ${format}, row ${row}`;
    await page.evaluate(([code, tag]) => globalThis.startGrid?.(code, tag), [
      format,
      locale,
    ] as const);
    await page.locator("#grid").click({ position: { x: 100, y: 44 + 28 * row } });

    for (const key of keys) await page.keyboard.press(key);
    await expect(editor, name).toHaveValue(shown);

    await page.keyboard.press("Enter");
    const cell = await page.evaluate(
      (at) => globalThis.percentGrid?.store.getCell({ sheet: "s", row: at, col: 0 }).resolved,
      row,
    );
    expect(cell, name).toBe(stored);
  }
});
