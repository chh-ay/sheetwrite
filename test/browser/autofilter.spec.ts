import type { Page } from "@playwright/test";

import { expect, nextFrames, test } from "./fixtures.js";

// Excel's AutoFilter, driven through the header buttons, the dropdown and the
// keyboard, and the validation list and checkbox editors, on the Vue
// workbench's grid in one boot.

const SHEET = "autofilter";
const ROWS: (string | number)[][] = [
  ["Item", "Qty"],
  ["apple", 3],
  ["Apricot", 12],
  ["banana", 7],
  ["fig", 20],
  ["grape", 12],
];

/** A sheet of `rows`, active and with B2 selected; null leaves a cell empty. */
async function open(page: Page, rows: readonly (readonly (string | number | null)[])[] = ROWS) {
  await page.goto("/vue/");
  await page.waitForSelector(".sheetwrite canvas", { state: "attached", timeout: 15_000 });
  await expect
    .poll(() => page.evaluate(() => Boolean(window.__sheetwriteVueWorkbench?.grid)))
    .toBe(true);
  await page.evaluate(
    ([sheet, values]) => {
      const grid = window.__sheetwriteVueWorkbench?.grid;
      if (!grid) throw new Error("Vue grid is unavailable");
      grid.addSheet({
        id: sheet,
        name: "Filter",
        rowCount: 20,
        columns: (values[0] ?? []).map((_value, col) => ({
          key: `c${col}`,
          header: String.fromCharCode(65 + col),
          width: col === 0 ? 120 : 80,
          type: values.some((row) => typeof row[col] === "number") ? "number" : "text",
        })),
      });
      grid.setActiveSheet(sheet);
      grid.applyTransaction({
        patches: values.flatMap((row, r) =>
          row.flatMap((value, col) =>
            value === null
              ? []
              : [
                  {
                    op: "set" as const,
                    addr: { sheet, row: r, col },
                    value: { kind: "literal" as const, value },
                  },
                ],
          ),
        ),
      });
      grid.setSelection({ kind: "cell", addr: { sheet, row: 1, col: 1 } });
    },
    [SHEET, rows] as const,
  );
  await page.locator(".sw-demo-grid .sheetwrite").focus();
}

/** The Item column's text of every shown row, from the store's view. */
function shown_items(page: Page): Promise<unknown[]> {
  return page.evaluate((sheet) => {
    const store = window.__sheetwriteVueWorkbench?.grid.store;
    if (!store || !("viewRowCount" in store)) throw new Error("no store view");
    const view = store as unknown as {
      viewRowCount(sheet: string): number;
      dataRowAt(sheet: string, row: number): number;
      getCell(addr: { sheet: string; row: number; col: number }): { resolved: unknown };
    };
    const items: unknown[] = [];
    for (let row = 0; row < view.viewRowCount(sheet); row++) {
      const value = view.getCell({ sheet, row: view.dataRowAt(sheet, row), col: 0 }).resolved;
      if (value !== null) items.push(value);
    }
    return items;
  }, SHEET);
}

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("the filter dropdown fills the screen under its column's name, with every value, OK, Cancel and Close in reach", async ({
    page,
  }) => {
    await open(page);
    const grid = page.locator(".sw-demo-grid .sheetwrite");
    await grid.press("ControlOrMeta+Shift+L");
    const button = page.locator(".sw-demo-grid .sheetwrite-autofilter-button").first();
    await nextFrames(page);
    const box = await button.boundingBox();
    if (!box) throw new Error("no filter button for the Item column");
    await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);

    const dialog = page.getByRole("dialog", { name: "Filter Item" });
    await expect(dialog).toBeVisible();
    const screen = page.viewportSize();
    expect(await dialog.boundingBox()).toEqual({
      x: 0,
      y: 0,
      width: screen?.width,
      height: screen?.height,
    });

    // Every value shows whole inside the list, without a scroll.
    const list = dialog.getByRole("listbox", { name: "Values of Item" });
    const shown = await list.boundingBox();
    if (!shown) throw new Error("no value list");
    for (const item of ROWS.slice(1).map(([name]) => String(name))) {
      const row = await list.getByRole("option", { name: item }).boundingBox();
      expect(row, item).not.toBeNull();
      expect(row && row.y >= shown.y && row.y + row.height <= shown.y + shown.height, item).toBe(
        true,
      );
    }
    for (const name of [/^OK/, /^Cancel$/]) {
      const footer = await dialog.getByRole("button", { name }).boundingBox();
      expect(footer && footer.y + footer.height <= (screen?.height ?? 0), String(name)).toBe(true);
    }

    // The column's name heads the screen, and Close, a finger's size, cancels.
    await expect(dialog.getByRole("heading", { name: "Item" })).toBeVisible();
    const close = dialog.getByRole("button", { name: "Close Item" });
    const close_box = await close.boundingBox();
    expect(close_box && Math.min(close_box.width, close_box.height)).toBeGreaterThanOrEqual(44);
    await list.getByRole("option", { name: "fig" }).tap();
    await close.tap();
    await expect(dialog).toBeHidden();
    await expect.poll(() => shown_items(page)).toHaveLength(ROWS.length);
  });

  test("a tap on a validation list's item stores it @portability", async ({
    page,
    browserName: browser_name,
  }) => {
    test.skip(browser_name === "firefox", "Firefox has no mobile emulation");
    await open(page);
    await page.evaluate((sheet) => {
      const grid = window.__sheetwriteVueWorkbench?.grid;
      if (!grid) throw new Error("Vue grid is unavailable");
      grid.setValidationRule({
        id: "touch-list",
        range: { sheet, start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
        condition: { kind: "list", values: ["apple", "pear", "plum"] },
        policy: "reject",
      });
      grid.setSelection({ kind: "cell", addr: { sheet, row: 1, col: 0 } });
    }, SHEET);
    await page.locator(".sw-demo-grid .sheetwrite").press("Alt+ArrowDown");
    const choices = page.getByRole("listbox", { name: "Choices" });
    await choices.getByRole("option", { name: "pear" }).tap();
    await expect(choices).toBeHidden();
    await expect.poll(() => shown_items(page)).toContain("pear");
  });
});

test("AutoFilter (values, Number Filters, search, Clear) and validation editors from the header buttons and the keyboard", async ({
  page,
}) => {
  await open(page);
  const grid = page.locator(".sw-demo-grid .sheetwrite");
  const buttons = page.locator(".sw-demo-grid .sheetwrite-autofilter-button");
  // The glyphs drawn over the buttons, from the icon sheet.
  const glyphs = page.locator(".sw-demo-grid .sheetwrite-autofilter-glyph.sheetwrite-icon");
  const item_dialog = page.getByRole("dialog", { name: "Filter Item" });
  const qty_dialog = page.getByRole("dialog", { name: "Filter Qty" });
  const item_values = item_dialog.getByRole("listbox", { name: "Values of Item" });
  const filters = () =>
    page.evaluate(() => [...(window.__sheetwriteVueWorkbench?.grid.getColumnFilters() ?? [])]);

  // Ctrl+Shift+L shows the buttons; a value filter from a real pointer hit on
  // the button over the canvas hides the unticked rows, and the header stays.
  await grid.press("ControlOrMeta+Shift+L");
  await expect(buttons).toHaveCount(2);
  await expect(buttons.first()).toHaveAttribute("data-filtered", "false");
  await expect(glyphs.first()).toHaveAttribute("data-icon", "filterArrow");
  await nextFrames(page);
  const box = await buttons.first().boundingBox();
  if (!box) throw new Error("no filter button for the Item column");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(item_dialog).toBeVisible();
  await item_values.getByRole("option", { name: "banana" }).click();
  await item_values.getByRole("option", { name: "fig" }).click();
  await item_dialog.getByRole("button", { name: "OK" }).click();
  await expect(item_dialog).toBeHidden();
  await expect.poll(() => shown_items(page)).toEqual(["Item", "apple", "Apricot", "grape"]);
  await expect(buttons.first()).toHaveAttribute("data-filtered", "true");
  await expect(glyphs.first()).toHaveAttribute("data-icon", "filterActive");
  // The header cell keeps the selection, as in Excel.
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.getSelection()))
    .toEqual({ kind: "cell", addr: { sheet: SHEET, row: 0, col: 0 } });
  // Undo brings the rows back; redo hides them again.
  await grid.press("ControlOrMeta+z");
  await expect.poll(() => shown_items(page)).toHaveLength(ROWS.length);
  await grid.press("ControlOrMeta+Shift+z");
  await expect.poll(() => shown_items(page)).toHaveLength(4);
  // Ctrl+Shift+L again turns the AutoFilter off and removes its buttons.
  await grid.press("ControlOrMeta+Shift+L");
  await expect(buttons).toHaveCount(0);
  await expect(glyphs).toHaveCount(0);

  // B1 is the Qty header: Alt+Down opens its dropdown. A Number Filters
  // condition, then Clear Filter From, each give the grid its focus back.
  await grid.press("ArrowRight");
  await grid.press("ControlOrMeta+Shift+L");
  await grid.press("Alt+ArrowDown");
  await expect(qty_dialog).toBeVisible();
  await qty_dialog.getByRole("button", { name: "Number Filters" }).click();
  await qty_dialog.getByRole("menuitem", { name: "Greater Than…" }).click();
  const form = qty_dialog.getByRole("form", { name: "Custom AutoFilter for Qty" });
  await form.getByRole("textbox", { name: "Value 1" }).fill("10");
  await form.getByRole("textbox", { name: "Value 1" }).press("Enter");
  await expect
    .poll(filters)
    .toEqual([[1, { kind: "custom", join: "and", conditions: [{ op: "gt", value: 10 }] }]]);
  await expect.poll(() => shown_items(page)).toEqual(["Item", "Apricot", "fig", "grape"]);
  await expect(grid).toBeFocused();
  await grid.press("Alt+ArrowDown");
  await qty_dialog.getByRole("button", { name: 'Clear Filter From "Qty"' }).click();
  await expect.poll(filters).toEqual([]);
  await expect.poll(() => shown_items(page)).toHaveLength(ROWS.length);
  // Escape closes the dropdown without a change and gives the grid its focus back.
  await grid.press("Alt+ArrowDown");
  await expect(qty_dialog).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(qty_dialog).toBeHidden();
  await expect(grid).toBeFocused();

  // The dropdown is keyboard-usable: search, arrows, Space and Enter.
  await grid.press("ArrowLeft");
  await grid.press("Alt+ArrowDown");
  await expect(item_dialog).toBeVisible();
  await item_dialog.getByRole("searchbox", { name: "Search values of Item" }).focus();
  await page.keyboard.type("ap");
  await page.keyboard.press("ArrowDown");
  await expect(item_values).toBeFocused();
  await expect(item_values.getByRole("option")).toHaveText([
    "(Select All Search Results)",
    "Add current selection to filter",
    // Each value counts its rows.
    "apple 1",
    "Apricot 1",
    "grape 1",
  ]);
  // Untick "apple", then apply: only the other search results stay.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press(" ");
  await page.keyboard.press("Enter");
  await expect.poll(() => shown_items(page)).toEqual(["Item", "Apricot", "grape"]);

  // Validation editors on the orders sheet. The rules are host configuration
  // (public API); each editor opens through user input on the grid host.
  const order_cell = (row: number) =>
    page.evaluate(
      (at) =>
        window.__sheetwriteVueWorkbench?.grid.store.getCell({ sheet: "orders", row: at, col: 0 })
          .resolved,
      row,
    );
  await page.evaluate(() => {
    const vue_grid = window.__sheetwriteVueWorkbench?.grid;
    if (!vue_grid) throw new Error("Vue grid is unavailable");
    vue_grid.setActiveSheet("orders");
    vue_grid.setValidationRule({
      id: "browser-list",
      range: { sheet: "orders", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
      condition: { kind: "list", values: [1, 2, 3] },
      policy: "reject",
      helpText: "Choose an order ID",
    });
    vue_grid.setValidationRule({
      id: "browser-checkbox",
      range: { sheet: "orders", start: { row: 1, col: 0 }, end: { row: 1, col: 0 } },
      condition: { kind: "checkbox", checkedValue: true, uncheckedValue: false },
      policy: "reject",
    });
    vue_grid.setSelection({ kind: "cell", addr: { sheet: "orders", row: 0, col: 0 } });
  });
  // Alt+Down opens a list rule's list, as in Excel (F2 edits a list cell's
  // text). Typing filters the open list; Enter stores the item the text names
  // and closes it.
  await grid.press("Alt+ArrowDown");
  const choices = page.getByRole("listbox", { name: "Choices" });
  await expect(choices).toBeVisible();
  await page.keyboard.type("2");
  await page.keyboard.press("Enter");
  await expect(choices).toBeHidden();
  await expect.poll(() => order_cell(0)).toBe(2);
  // F2 on a checkbox cell opens its checkbox, which Space toggles.
  await page.evaluate(() =>
    window.__sheetwriteVueWorkbench?.grid.setSelection({
      kind: "cell",
      addr: { sheet: "orders", row: 1, col: 0 },
    }),
  );
  await grid.press("F2");
  await expect(page.getByRole("checkbox", { name: "Toggle checkbox" })).toBeVisible();
  await page.keyboard.press(" ");
  await expect.poll(() => order_cell(1)).toBe(true);
});

test("a table's own AutoFilter filters from its header buttons beside the sheet AutoFilter", async ({
  page,
}) => {
  // Table1 on A1:B6; the sheet's AutoFilter on D1:D6.
  await open(page, [
    ["Item", "Qty", null, "Code"],
    ["apple", 3, null, "x"],
    ["Apricot", 12, null, "y"],
    ["banana", 7, null, "x"],
    ["fig", 20, null, "y"],
    ["grape", 12, null, "x"],
  ]);
  await page.evaluate((sheet) => {
    const grid = window.__sheetwriteVueWorkbench?.grid;
    if (!grid) throw new Error("Vue grid is unavailable");
    grid.applyTransaction({
      patches: [
        {
          op: "addTable",
          table: {
            id: "browser-table",
            name: "Table1",
            range: { sheet, start: { row: 0, col: 0 }, end: { row: 5, col: 1 } },
            columns: [
              { id: "item", name: "Item" },
              { id: "qty", name: "Qty" },
            ],
            headerRow: true,
            totalsRow: false,
            style: { name: "TableStyleMedium2", showRowStripes: true },
            autoFilter: { name: "autoFilter", attributes: {}, text: "", children: [] },
          },
        },
      ],
    });
    grid.setAutoFilter({ sheet, start: { row: 0, col: 3 }, end: { row: 5, col: 3 } });
  }, SHEET);
  const grid = page.locator(".sw-demo-grid .sheetwrite");
  const buttons = page.locator(".sw-demo-grid .sheetwrite-autofilter-button");
  const item_dialog = page.getByRole("dialog", { name: "Filter Item" });
  const code_dialog = page.getByRole("dialog", { name: "Filter Code" });
  const table_filter = () =>
    page.evaluate(
      (sheet) =>
        window.__sheetwriteVueWorkbench?.grid.store
          .getWorkbook()
          .sheets.find(({ id }) => id === sheet)?.tables?.[0]?.columns[0]?.filter ?? null,
      SHEET,
    );
  const select = (row: number, col: number) =>
    page.evaluate(
      ([sheet, at_row, at_col]) =>
        window.__sheetwriteVueWorkbench?.grid.setSelection({
          kind: "cell",
          addr: { sheet, row: at_row, col: at_col },
        }),
      [SHEET, row, col] as const,
    );

  // The table's header shows its own buttons beside the sheet's.
  await expect(buttons).toHaveCount(3);
  await nextFrames(page);
  // The leftmost button is A1's: the table's Item column.
  const boxes = await Promise.all((await buttons.all()).map((button) => button.boundingBox()));
  const box = boxes
    .filter((candidate) => candidate !== null)
    .sort((left, right) => left.x - right.x)[0];
  if (!box) throw new Error("no filter button for the table's Item column");
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  await expect(item_dialog).toBeVisible();
  const item_values = item_dialog.getByRole("listbox", { name: "Values of Item" });
  await item_values.getByRole("option", { name: "banana" }).click();
  await item_values.getByRole("option", { name: "fig" }).click();
  await item_dialog.getByRole("button", { name: "OK" }).click();
  await expect.poll(() => shown_items(page)).toEqual(["Item", "apple", "Apricot", "grape"]);
  await expect
    .poll(table_filter)
    .toEqual({ kind: "values", values: ["apple", "Apricot", "grape"] });
  await expect(buttons.and(page.locator('[data-filtered="true"]'))).toHaveCount(1);
  // The sheet's own filters stay as they were.
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteVueWorkbench?.grid.getColumnFilters().size))
    .toBe(0);

  // The sheet's AutoFilter hides rows too: a row either one hides is hidden.
  await select(0, 3);
  await grid.press("Alt+ArrowDown");
  await expect(code_dialog).toBeVisible();
  await code_dialog
    .getByRole("listbox", { name: "Values of Code" })
    .getByRole("option", { name: "y" })
    .click();
  await code_dialog.getByRole("button", { name: "OK" }).click();
  await expect.poll(() => shown_items(page)).toEqual(["Item", "apple", "grape"]);

  // Data › Filter in the table turns only its AutoFilter off, which shows its rows.
  await select(1, 0);
  await grid.press("ControlOrMeta+Shift+L");
  await expect(buttons).toHaveCount(1);
  await expect.poll(() => shown_items(page)).toEqual(["Item", "apple", "banana", "grape"]);
  await expect.poll(table_filter).toBeNull();
  // Undo brings the buttons and the filter back.
  await grid.press("ControlOrMeta+z");
  await expect(buttons).toHaveCount(3);
  await expect.poll(() => shown_items(page)).toEqual(["Item", "apple", "grape"]);
});
