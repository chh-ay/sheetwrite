import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import {
  canvasPainted,
  expect,
  focusAt,
  gridCellTexts,
  hasOpaqueForeground,
  resizeViewport,
  test,
} from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteTestGrid?: Grid | undefined;
  }
}

const GRID = ".sheetwrite";
const CANVAS = `${GRID} .sheetwrite-canvas`;
const SCROLLER = `${GRID} .sheetwrite-scroller`;
const START_TIMEOUT_MS = 20_000;

async function grid_painted(page: Page): Promise<void> {
  await expect
    .poll(() => gridCellTexts(page, GRID), { timeout: START_TIMEOUT_MS })
    .toContain("Order 1");
  await expect.poll(() => canvasPainted(page, CANVAS), { timeout: START_TIMEOUT_MS }).toBe(true);
}

async function open(page: Page, query = ""): Promise<void> {
  await page.goto(`/test/grid/${query}`);
  await grid_painted(page);
}

/** Selects a cell of the orders by the API, then types into it. */
async function type_into(page: Page, row: number, col: number, text: string): Promise<void> {
  await page.evaluate(
    (cell) =>
      window.__sheetwriteTestGrid?.setSelection({
        kind: "cell",
        addr: { sheet: "orders", ...cell },
      }),
    { row, col },
  );
  await page.locator(GRID).focus();
  await page.keyboard.type(text);
  await page.keyboard.press("Enter");
}

function first_order_status(page: Page): Promise<unknown> {
  return page.evaluate(
    () => window.__sheetwriteTestGrid?.store.getCell({ sheet: "orders", row: 0, col: 1 }).resolved,
  );
}

function sheet_names(page: Page): Promise<string[] | undefined> {
  return page.evaluate(() =>
    window.__sheetwriteTestGrid?.store.getWorkbook().sheets.map((sheet) => sheet.name),
  );
}

async function worker_frame(page: Page): Promise<number> {
  return Number(await page.locator(CANVAS).getAttribute("data-worker-frame"));
}

test("the canvas paints cells in a DPR 2 backing store @dpr2-render @fixture", async ({ page }) => {
  await open(page);
  const canvas = await page.locator(CANVAS).evaluate((element) => {
    if (!(element instanceof HTMLCanvasElement)) throw new Error("The grid has no canvas");
    const context = element.getContext("2d");
    if (!context) throw new Error("The canvas has no 2D context");
    const bounds = element.getBoundingClientRect();
    return {
      ratio: window.devicePixelRatio,
      size: [element.width, element.height],
      css_size: [bounds.width, bounds.height],
      pixels: Array.from(context.getImageData(128, 80, 256, 160).data),
    };
  });
  expect(canvas.ratio).toBe(2);
  expect(canvas.size).toEqual(canvas.css_size.map((length) => Math.round(length * 2)));
  expect(hasOpaqueForeground(canvas.pixels)).toBe(true);
});

test("F6, and Escape then Tab, hand the focus to the page after or before the grid @fixture", async ({
  page,
}) => {
  await open(page);
  for (const [keys, side] of [
    [["F6"], "after"],
    [["Shift+F6"], "before"],
    [["Escape", "Tab"], "after"],
    [["Escape", "Shift+Tab"], "before"],
  ] as const) {
    await page.locator(GRID).focus();
    await expect.poll(() => focusAt(page, GRID)).toBe("grid");
    for (const key of keys) await page.keyboard.press(key);
    expect(await focusAt(page, GRID), keys.join(" then ")).toBe(side);
  }
});

test("destroy leaves no canvas and no Worker, and a new grid starts clean @fixture", async ({
  page,
}) => {
  await open(page, "?renderer=worker");
  expect(page.workers()).toHaveLength(1);
  await type_into(page, 0, 1, "Shipped");
  await expect.poll(() => first_order_status(page)).toBe("Shipped");

  await page.getByRole("button", { name: "Destroy" }).click();
  await expect(page.locator(GRID)).toHaveCount(0);
  await expect(page.locator("canvas")).toHaveCount(0);
  await expect.poll(() => page.workers().length).toBe(0);

  await page.getByRole("button", { name: "Create" }).click();
  await grid_painted(page);
  await expect(page.locator(CANVAS)).toHaveCount(1);
  expect(await first_order_status(page)).toBe("Open");
});

test("the Worker renderer paints, and repaints a cached view after a scroll of less than a row @portability @fixture", async ({
  page,
}) => {
  await open(page, "?renderer=worker");
  expect(await page.evaluate(() => window.__sheetwriteTestGrid?.rendererKind())).toBe("worker");
  // The Worker needs no cross-origin isolation.
  expect(await page.evaluate(() => globalThis.crossOriginIsolated)).toBe(false);

  const scroll_top = () => page.locator(SCROLLER).evaluate((element) => element.scrollTop);
  await page.locator(SCROLLER).hover();
  // The first step may change the rows in view. The second doesn't, so it paints from the cache.
  for (const is_cached of [false, true]) {
    const frame = await worker_frame(page);
    const cells = await gridCellTexts(page, GRID);
    const top = await scroll_top();
    await page.mouse.wheel(0, 4);
    await expect.poll(scroll_top).toBeGreaterThan(top);
    await expect.poll(() => worker_frame(page)).toBeGreaterThan(frame);
    if (is_cached) expect(await gridCellTexts(page, GRID)).toEqual(cells);
  }
  await expect.poll(() => canvasPainted(page, CANVAS)).toBe(true);
});

test.describe(() => {
  // The blocked Worker file logs an error on purpose.
  test.use({ allowErrors: true });

  test("a Worker whose file does not load falls back to the main thread, and the grid takes edits @portability @fixture", async ({
    page,
  }) => {
    const page_errors: string[] = [];
    page.on("pageerror", (error) => page_errors.push(error.message));
    let blocked_files = 0;
    await page.route("**/assets/worker-*.js", (route) => {
      blocked_files += 1;
      return route.abort("failed");
    });

    await page.goto("/test/grid/?renderer=worker");
    await page.waitForFunction(() => window.__sheetwriteTestGrid, null, {
      timeout: START_TIMEOUT_MS,
    });
    // At once, not after the 10 s that a silent Worker gets.
    await expect
      .poll(() => page.evaluate(() => window.__sheetwriteTestGrid?.rendererKind()))
      .toBe("canvas");
    await grid_painted(page);
    expect(blocked_files).toBe(1);
    await expect.poll(() => page.workers().length).toBe(0);
    await type_into(page, 0, 1, "Shipped");
    await expect.poll(() => first_order_status(page)).toBe("Shipped");
    expect(page_errors).toEqual([]);
  });
});

test("a right-click while the context menu's code loads opens the menu once it has arrived @portability @fixture", async ({
  page,
}) => {
  // The grid loads the menu after its first paint; hold that load back.
  const requested = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  await page.route(/\/context-menu[.-][^/]*\.js$/, async (route) => {
    requested.resolve();
    await release.promise;
    await route.continue();
  });
  await open(page);
  await requested.promise;

  await page.locator(SCROLLER).click({ button: "right", position: { x: 160, y: 80 } });
  const menu = page.locator(`${GRID} .sheetwrite-context-menu`);
  await expect(menu).toHaveCount(0);

  release.resolve();
  await expect(menu.getByRole("menuitem", { name: /^Copy/ })).toBeVisible();
});

test("sheet tabs rename, add and reorder by keyboard, and refuse a duplicate name @portability @fixture", async ({
  page,
}) => {
  await open(page, "?tabs");
  const options = page.getByRole("button", { name: "Options for Orders sheet" });
  const insert = page.getByRole("menuitem", { name: "Insert a sheet before Orders" });
  await options.focus();
  await page.keyboard.press("ArrowDown");
  await expect(insert).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(options).toBeFocused();
  await expect(options).toHaveAttribute("aria-expanded", "false");

  await page.keyboard.press("ArrowDown");
  await expect(insert).toBeFocused();
  // WebKit does not focus a pressed button, and the press must not close the menu first.
  await page.getByRole("menuitem", { name: "Rename Orders sheet" }).click();
  const editor = page.getByRole("textbox", { name: "Rename Orders sheet" });
  await editor.fill("Suppliers");
  await editor.press("Enter");
  await expect(page.locator(`${GRID} [role="alert"][data-code="duplicate"]`)).toBeVisible();
  await expect(editor).toBeFocused();
  expect(await sheet_names(page)).toEqual(["Orders", "Suppliers"]);
  await editor.fill("Purchases");
  await editor.press("Enter");
  await expect(page.getByRole("tab", { name: "Purchases sheet" })).toBeVisible();

  // As in Excel, the new sheet comes after the active one.
  const add = page.getByRole("button", { name: "Add sheet", exact: true });
  await add.focus();
  await add.press("Enter");
  const added = page.getByRole("tab", { name: "Sheet3 sheet" });
  await expect(added).toHaveAttribute("aria-selected", "true");
  expect(await sheet_names(page)).toEqual(["Purchases", "Sheet3", "Suppliers"]);
  await added.focus();
  await page.keyboard.press("Control+Shift+ArrowRight");
  await expect.poll(() => sheet_names(page)).toEqual(["Purchases", "Suppliers", "Sheet3"]);
});

test("the toolbar works by keyboard, and a narrow window moves commands into More commands @portability @fixture", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1568, height: 869 });
  await open(page, "?toolbar");
  const toolbar = page.getByRole("toolbar", { name: "Spreadsheet formatting" });
  const bold = toolbar.getByRole("button", { name: "Bold", exact: true });
  await bold.focus();
  await bold.press("ArrowRight");
  await expect(toolbar.locator('[data-command="italic"]')).toBeFocused();
  await page.keyboard.press("ArrowLeft");
  await expect(bold).toBeFocused();
  await expect(bold).toHaveAttribute("aria-pressed", "false");
  await bold.press("Space");
  await expect(bold).toHaveAttribute("aria-pressed", "true");
  await bold.press("Escape");
  await expect(page.locator(GRID)).toBeFocused();

  const border = toolbar.locator('[data-command="border"]');
  await expect(border).toBeVisible();
  await resizeViewport(page, { width: 640, height: 869 });
  await expect(border).toBeHidden();
  const more = toolbar.getByRole("button", { name: "More commands" });
  await more.focus();
  await more.press("Enter");
  const overflow = page.getByRole("group", { name: "More commands" });
  await expect(overflow.locator('[data-command="zoom"]')).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(overflow).toBeHidden();
  await expect(more).toBeFocused();
  await expect(more).toHaveAttribute("aria-expanded", "false");
});

test("read-only switches live: no editor opens and no sheet can be added @fixture", async ({
  page,
}) => {
  await open(page, "?tabs");
  const read_only = page.getByRole("button", { name: "Read-only" });
  const add_sheet = page.getByRole("button", { name: "Add sheet", exact: true });
  const editor = page.locator(`${GRID} .sheetwrite-editor`);
  const begin_edit = () =>
    page.evaluate(() => window.__sheetwriteTestGrid?.beginEdit(0, 1, "Shipped"));
  await expect(add_sheet).toBeVisible();

  await read_only.click();
  await expect(page.locator(`${GRID} [role="grid"]`)).toHaveAttribute("aria-readonly", "true");
  await expect(add_sheet).toHaveCount(0);
  await begin_edit();
  await expect(editor).toHaveCount(0);

  await read_only.click();
  await expect(add_sheet).toBeVisible();
  await begin_edit();
  await expect(editor).toBeVisible();
});
