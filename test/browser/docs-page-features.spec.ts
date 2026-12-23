import { createRequire } from "node:module";

import type { Page } from "@playwright/test";

import { BOX_ROUNDING_PX, expect, test, waitForHydration } from "./fixtures.js";

// The Try it playground on runnable examples (run, edit, error, reset), the
// page actions and the changelog feed.

/** The engine loads on the first run; a cold run can take a few seconds in CI. */
const RUN_TIMEOUT_MS = 30_000;
const PLAYGROUND_SCRIPT = /RunnableCode|Playground|run-example|sucrase/i;

/** The script files a page requests from now on. */
function script_requests(page: Page): string[] {
  const scripts: string[] = [];
  page.on("request", (request) => {
    if (request.resourceType() === "script") scripts.push(new URL(request.url()).pathname);
  });
  return scripts;
}

// @portability: each engine reports an error's line from its own stack format.
test("Try it runs the example, reruns an edit, reports an error at its line, and resets @portability", async ({
  page,
}) => {
  const scripts = script_requests(page);
  await page.goto("/docs/start/first-grid/");
  await waitForHydration(page);
  // Nothing of the playground loads before the reader asks for it.
  expect(scripts.filter((path) => /Playground|run-example|sucrase/i.test(path))).toEqual([]);

  await page.getByRole("button", { name: "Try it" }).first().click();
  const playground = page.getByRole("region", { name: "Complete first grid" });
  const status = playground.getByRole("status");
  await expect(status).toHaveText(/^Ran in \d+ ms/, { timeout: RUN_TIMEOUT_MS });
  const frame = playground.frameLocator("iframe");
  await expect(frame.locator("#grid canvas").first()).toBeAttached();

  const editor = playground.getByRole("textbox", { name: "Code of Complete first grid" });
  const original = await editor.inputValue();
  expect(original).toContain("createGrid(host, { workbook, data })");
  await editor.fill(
    `${original}\nconsole.log("total", grid.store.getCell({ sheet: "sales", row: 0, col: 1 }).resolved);`,
  );
  await playground.getByRole("button", { name: "Run" }).click();
  await expect(status).toHaveText(/^Ran in \d+ ms, 1 console line\.$/, { timeout: RUN_TIMEOUT_MS });
  await expect(playground.getByRole("list", { name: "Console output" })).toHaveText("total 12");

  await editor.fill(
    "const first = 1;\nconst second = first + 1;\nthrow new RangeError(`broken at ${second}`);",
  );
  await editor.press("Control+Enter");
  const alert = playground.getByRole("alert");
  await expect(alert).toContainText("RangeError broken at 2", { timeout: RUN_TIMEOUT_MS });
  await expect(alert.getByRole("button", { name: "Line 3" })).toBeVisible();
  await expect(status).toHaveText("The example stopped with an error.");

  await editor.fill("const value: number = ;");
  await playground.getByRole("button", { name: "Run" }).click();
  await expect(alert).toContainText("SyntaxError", { timeout: RUN_TIMEOUT_MS });
  await expect(alert.getByRole("button", { name: "Line 1" })).toBeVisible();

  await playground.getByRole("button", { name: "Reset" }).click();
  await expect(editor).toHaveValue(original);
  await expect(alert).toHaveCount(0);
  await expect(status).toHaveText(/^Ran in \d+ ms/, { timeout: RUN_TIMEOUT_MS });
  await expect(frame.locator("#grid canvas").first()).toBeAttached();
});

/** TypeScript (about 53 MB uncompressed from the local route) downloads and compiles once. */
const TYPES_TIMEOUT_MS = 60_000;
const COMPILER_REQUEST = /tsc[^/]*\.wasm$|type-check/;
/** Where the playground fetches the compiler (docs/src/playground/typescript-wasm.json). */
const UNPKG_COMPILER = "https://unpkg.com/@typescript/typescript-wasip1-wasm@*/lib/tsc.wasm";
/**
 * unpkg's response, served from the installed package so the test needs no
 * network; its bytes are the ones the pinned hash describes.
 */
const COMPILER_RESPONSE = {
  path: createRequire(new URL("../../docs/package.json", import.meta.url)).resolve(
    "@typescript/typescript-wasip1-wasm/lib/tsc.wasm",
  ),
  contentType: "application/wasm",
  headers: { "access-control-allow-origin": "*" },
};

test("Check types loads TypeScript only on request, after the run, lists real errors, and is remembered", async ({
  page,
}) => {
  const requests: string[] = [];
  page.on("request", (request) => requests.push(new URL(request.url()).pathname));
  const compiler = () => requests.filter((path) => COMPILER_REQUEST.test(path));
  // The run's status at the moment TypeScript is fetched.
  const status_at_fetch: string[] = [];
  await page.route(UNPKG_COMPILER, async (route) => {
    status_at_fetch.push(
      (await page.locator(".sw-playground__label [role=status]").textContent()) ?? "",
    );
    await route.fulfill(COMPILER_RESPONSE);
  });

  await page.goto("/docs/");
  await waitForHydration(page);
  await page.goto("/docs/start/first-grid/");
  await waitForHydration(page);
  await page.getByRole("button", { name: "Try it" }).first().click();
  const playground = page.getByRole("region", { name: "Complete first grid" });
  const run_status = playground.locator(".sw-playground__label [role=status]");
  await expect(run_status).toHaveText(/^Ran in \d+ ms/, { timeout: RUN_TIMEOUT_MS });
  // Other pages, the page itself and the run load nothing of the type checker.
  expect(compiler()).toEqual([]);

  const toggle = playground.getByRole("button", { name: /^Check types/ });
  await expect(toggle).toHaveAttribute("aria-pressed", "false");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  const types = playground.getByRole("region", { name: "Type check" });
  await expect(types.getByRole("status")).toHaveText("No type errors", {
    timeout: TYPES_TIMEOUT_MS,
  });
  expect(compiler().some((path) => /tsc[^/]*\.wasm$/.test(path))).toBe(true);

  const editor = playground.getByRole("textbox", { name: "Code of Complete first grid" });
  const original = await editor.inputValue();
  await editor.fill(
    original.replace(
      "createGrid(host, { workbook, data })",
      "createGrid(host, { workbook, data, rows: 3 })",
    ),
  );
  await expect(types.getByRole("status")).toHaveText("1 type error", { timeout: TYPES_TIMEOUT_MS });
  const error = types.getByRole("button", { name: /^Line \d+/ });
  await expect(error).toContainText("Object literal may only specify known properties");
  const line = Number(/Line (\d+)/.exec((await error.textContent()) ?? "")?.[1]);
  await error.focus();
  await page.keyboard.press("Enter");
  await expect(editor).toBeFocused();
  await expect(error).toHaveAttribute("aria-current", "true");
  await expect(playground.locator(".sw-playground__line").nth(line - 1)).toHaveAttribute(
    "data-error",
    "",
  );

  // The choice is kept: the next visit checks types after the run, without a click.
  requests.length = 0;
  status_at_fetch.length = 0;
  await page.reload();
  await waitForHydration(page);
  expect(compiler()).toEqual([]);
  await page.getByRole("button", { name: "Try it" }).first().click();
  await expect(types.getByRole("status")).toHaveText("No type errors", {
    timeout: TYPES_TIMEOUT_MS,
  });
  await expect(toggle).toHaveAttribute("aria-pressed", "true");
  expect(status_at_fetch.length).toBeGreaterThan(0);
  for (const status of status_at_fetch) expect(status).toMatch(/^Ran in \d+ ms/);

  await toggle.click();
  await expect(types).toBeHidden();
  expect(await page.evaluate(() => localStorage.getItem("sheetwrite-playground-types"))).toBeNull();
});

test("Check types says plainly when unpkg's TypeScript fails its hash, and the example keeps running", async ({
  page,
}) => {
  // The bytes of another file: the integrity check rejects them, as it would a tampered copy.
  await page.route(UNPKG_COMPILER, (route) =>
    route.fulfill({ ...COMPILER_RESPONSE, path: undefined, body: "not the pinned compiler" }),
  );
  await page.goto("/docs/start/first-grid/");
  await waitForHydration(page);
  await page.getByRole("button", { name: "Try it" }).first().click();
  const playground = page.getByRole("region", { name: "Complete first grid" });
  const run_status = playground.locator(".sw-playground__label [role=status]");
  await expect(run_status).toHaveText(/^Ran in \d+ ms/, { timeout: RUN_TIMEOUT_MS });

  await playground.getByRole("button", { name: /^Check types/ }).click();
  const types = playground.getByRole("region", { name: "Type check" });
  await expect(types.getByRole("status")).toHaveText(
    "Couldn't load TypeScript from unpkg.com. Turn it off and on to try again.",
    { timeout: TYPES_TIMEOUT_MS },
  );

  // The runner still takes new code: this run's own error comes back.
  const editor = playground.getByRole("textbox", { name: "Code of Complete first grid" });
  await editor.fill("throw new RangeError(`ran after the failed load`);");
  await playground.getByRole("button", { name: "Run" }).click();
  await expect(playground.getByRole("alert")).toContainText(
    "RangeError ran after the failed load",
    { timeout: RUN_TIMEOUT_MS },
  );
});

test("on a phone the editor wraps long lines in both layers, like the page's code block", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/docs/start/first-grid/");
  await waitForHydration(page);
  await page.getByRole("button", { name: "Try it" }).first().click();
  await expect(page.locator(".sw-playground").getByRole("status")).toHaveText(/^Ran in/, {
    timeout: RUN_TIMEOUT_MS,
  });
  const layout = await page
    .locator(".sw-playground__editor")
    .first()
    .evaluate((element) => {
      const pre = element.querySelector("pre");
      const textarea = element.querySelector("textarea");
      if (pre === null || textarea === null) throw new Error("The editor has no layers");
      return {
        fits:
          element.scrollWidth <= element.clientWidth &&
          textarea.scrollWidth <= textarea.clientWidth,
        preHeight: pre.getBoundingClientRect().height,
        textHeight: textarea.scrollHeight,
      };
    });
  expect(layout.fits).toBe(true);
  // Both layers wrap to the same rows, so the coloured text stays under the caret.
  expect(Math.abs(layout.preHeight - layout.textHeight)).toBeLessThanOrEqual(BOX_ROUNDING_PX);
});

test("every feature guide's runnable example runs without an error", async ({ page }) => {
  for (const path of [
    "/docs/features/formatting/conditional-formats/",
    "/docs/features/formatting/number-formats/",
    "/docs/features/formulas/dynamic-arrays-and-spills/",
    "/docs/features/analysis/charts/",
    "/docs/features/analysis/pivot-tables/",
  ]) {
    await page.goto(path);
    await waitForHydration(page);
    // The button shows under the closed "Full setup" disclosure and runs it without opening it.
    await expect(page.locator(".sw-runnable details").first(), path).not.toHaveAttribute("open");
    await page.getByRole("button", { name: "Try it" }).first().click();
    const playground = page.locator(".sw-playground");
    await expect(playground.getByRole("status"), path).toHaveText(/^Ran in \d+ ms/, {
      timeout: RUN_TIMEOUT_MS,
    });
    await expect(playground.getByRole("alert"), path).toHaveCount(0);
    await expect(playground.frameLocator("iframe").locator("#grid canvas").first()).toBeAttached();
  }
});

test("page actions edit the source and report a problem; pages without an example load no playground; the changelog links its feed", async ({
  page,
  request,
}) => {
  await page.goto("/docs/start/first-grid/");
  await expect(page.getByRole("link", { name: "Edit on GitHub" })).toHaveAttribute(
    "href",
    "https://github.com/chh-ay/sheetwrite/edit/develop/docs/src/content/docs/start/first-grid.mdx",
  );
  const report = new URL(
    (await page.getByRole("link", { name: "Report a problem" }).getAttribute("href")) ?? "",
  );
  expect(`${report.origin}${report.pathname}`).toBe(
    "https://github.com/chh-ay/sheetwrite/issues/new",
  );
  // The documentation form adds the documentation labels.
  expect(report.searchParams.get("template")).toBe("documentation.yml");
  expect(report.searchParams.get("pages")).toBe(
    "Your first grid: https://www.sheetwrite.dev/docs/start/first-grid/",
  );

  // A generated page has no source file to edit, and no runnable example.
  const scripts = script_requests(page);
  await page.goto("/docs/api/core/");
  await waitForHydration(page);
  await expect(page.getByRole("link", { name: "Report a problem" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Edit on GitHub" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Try it" })).toHaveCount(0);
  expect(scripts.filter((path) => PLAYGROUND_SCRIPT.test(path))).toEqual([]);

  await page.goto("/docs/releases/");
  await expect(page.getByRole("link", { name: "changelog RSS feed" })).toHaveAttribute(
    "href",
    "/changelog/rss.xml",
  );
  // Feed readers read the served HTML: the link is in its head, not only in the hydrated page.
  const html = await (await request.get("/docs/releases/")).text();
  expect(html.slice(0, html.indexOf("</head>"))).toContain('type="application/rss+xml"');
  const feed = await request.get("/changelog/rss.xml");
  expect(feed.ok()).toBe(true);
  expect(feed.headers()["content-type"]).toMatch(/xml/);
  expect(await feed.text()).toContain('<rss version="2.0"');
});

test("a type's closed rows: open without script, found by the browser's search, and no menu that does nothing @portability", async ({
  browser,
  page,
}) => {
  const address = "/docs/api/core/grid-options/";
  const text = page.locator(
    'tr.api-row-rest[data-in="grid-options-hyperlink-activation"] > td > div',
  );
  await page.goto(address);
  await expect(text).toBeHidden();
  await expect(page.locator("tr.api-row-rest").first()).toHaveAttribute("aria-hidden", "true");
  // What the browser does when its search finds text in a closed row.
  await text.evaluate((element) =>
    element.dispatchEvent(new Event("beforematch", { bubbles: true })),
  );
  await expect(text).toBeVisible();
  await expect(page.locator("#grid-options-hyperlink-activation button")).toHaveAttribute(
    "aria-expanded",
    "true",
  );

  const plain = await browser.newContext({ javaScriptEnabled: false });
  const read = await plain.newPage();
  await read.goto(new URL(address, page.url()).href);
  await expect(
    read.locator('tr.api-row-rest[data-in="grid-options-hyperlink-activation"] > td > div'),
  ).toBeVisible();
  await expect(read.getByRole("button", { name: "Open all rows" })).toBeHidden();
  await read.getByRole("button", { name: "Contents", exact: true }).click();
  await expect(read.getByRole("dialog", { name: "Contents" })).toBeVisible();
  await read.getByRole("button", { name: "Close contents" }).click();
  await expect(read.getByRole("dialog", { name: "Contents" })).toBeHidden();
  await plain.close();
});
