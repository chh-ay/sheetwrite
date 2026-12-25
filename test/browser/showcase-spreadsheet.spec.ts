import type { Locator, Page } from "@playwright/test";

import type { Grid, KeyBindings } from "../../packages/core/src/types.js";
import {
  expect,
  fitsViewport,
  focusAt,
  nextFrames,
  resizeViewport,
  screenshotPixels,
  spreadsheetShowcaseReady,
  tabKey,
  test,
} from "./fixtures.js";

// The spreadsheet showcase: the shell, the ribbon, and the grid's editors and
// dialogs with each engine's real keys, focus, layout and clipboard. One boot
// per test, several checks per boot.

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
    /** Class names of shell elements Chromium reported as shifted. */
    __sheetwriteShellShifts?: string[];
    __keyBindingEvents?: KeyBindings[];
  }
}

// Playwright gives the engines the host's text editing keys. On macOS, End
// scrolls a text field instead of moving the caret; ⌘→ moves it to the line end.
const LINE_END = process.platform === "darwin" ? "Meta+ArrowRight" : "End";

/**
 * The window in which the workbook, beside its steps, is wide enough for the
 * ribbon to show every group at its large size (1,316 px of host measured).
 */
const LARGE_RIBBON_WIDTH = 1_760;

async function open(page: Page, width = 1_600, height = 900): Promise<void> {
  await page.setViewportSize({ width, height });
  await page.goto("/showcases/spreadsheet/");
  await spreadsheetShowcaseReady(page);
}

async function select(page: Page, reference: string): Promise<void> {
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill(reference);
  await name_box.press("Enter");
}

function cell(page: Page, sheet: string, row: number, col: number) {
  return page.evaluate(
    ([sheet_id, r, c]) => {
      const stored = window.__sheetwriteSpreadsheetGrid?.store.getCell({
        sheet: sheet_id,
        row: r,
        col: c,
      });
      return { resolved: stored?.resolved ?? null, bold: stored?.style?.font?.bold === true };
    },
    [sheet, row, col] as const,
  );
}

/** Select `r0..r1` × `c0..c1` (data rows) on the active sheet and give the grid focus. */
async function select_range(page: Page, r0: number, c0: number, r1 = r0, c1 = c0): Promise<void> {
  await page.evaluate(
    ([start_row, start_col, end_row, end_col]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
      grid.setSelection({
        kind: "range",
        range: {
          sheet: grid.getActiveSheet(),
          start: { row: start_row, col: start_col },
          end: { row: end_row, col: end_col },
        },
      });
    },
    [r0, c0, r1, c1] as const,
  );
  await page.locator(".sheetwrite").first().focus();
}

/**
 * The dialog sits in the middle of the window, as Excel's do, even under the
 * docs site's `* { margin: 0 }` reset. Chromium centres it in the window less
 * the page's stable scrollbar gutter (`scrollbar-gutter: stable`), which no
 * DOM measure reports, so the centre may be up to half a scrollbar (8 px)
 * off. A dialog in the corner is hundreds of pixels off.
 */
async function expect_centred(page: Page, dialog: Locator): Promise<void> {
  const box = await dialog.boundingBox();
  if (!box) throw new Error("The dialog must have a box");
  const viewport = page.viewportSize();
  if (!viewport) throw new Error("The page must have a viewport");
  expect(Math.abs(box.x + box.width / 2 - viewport.width / 2)).toBeLessThanOrEqual(8);
  expect(Math.abs(box.y + box.height / 2 - viewport.height / 2)).toBeLessThanOrEqual(8);
}

/** Give B2:B50 a list rule with `fields`, select B10, which shows on screen, and focus the grid. */
async function region_rule(page: Page, fields: Record<string, unknown>): Promise<void> {
  await page.evaluate((extra) => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
    const sheet = grid.getActiveSheet();
    grid.setValidationRule({
      id: "region",
      range: { sheet, start: { row: 1, col: 1 }, end: { row: 49, col: 1 } },
      condition: { kind: "list", values: ["North", "South", "East", "West"] },
      policy: "reject",
      ...extra,
    });
    grid.setSelection({ kind: "cell", addr: { sheet, row: 9, col: 1 } });
  }, fields);
  await page.locator(".sheetwrite").first().focus();
}

/** The box of `locator` once two frames in a row show it in the same place. */
async function settled_box(page: Page, locator: Locator) {
  let box = await locator.boundingBox();
  for (;;) {
    await nextFrames(page);
    const next = await locator.boundingBox();
    if (JSON.stringify(next) === JSON.stringify(box)) return next;
    box = next;
  }
}

function region_at_b10(page: Page): Promise<unknown> {
  return page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    return grid?.store.getCell({ sheet: grid.getActiveSheet(), row: 9, col: 1 }).resolved;
  });
}

test("Tab stays in the sheet and F6 cycles the shell's parts; the ribbon layout follows host width until the user chooses a mode", async ({
  page,
}) => {
  await open(page, LARGE_RIBBON_WIDTH);

  // Tab moves between cells inside the grid, as in Excel, so the grid needs a
  // way out for the keyboard: F6 and Shift+F6, as Excel's F6 moves between
  // the parts of its window, and Escape then Tab.
  const shell_grid = ".sheetwrite-shell-grid";
  await select(page, "B2");
  await expect.poll(() => focusAt(page, shell_grid)).toBe("grid");
  // The grid names its way out in its description.
  await expect(page.locator(shell_grid)).toHaveAttribute("aria-description", /F6/);
  for (let press = 0; press < 3; press++) await page.keyboard.press("Tab");
  expect(await focusAt(page, shell_grid)).toBe("grid");
  for (const part of [
    ".sheetwrite-shell-tabs",
    ".sheetwrite-shell-status",
    ".sheetwrite-shell-toolbar-row",
    ".sheetwrite-shell-formula",
  ]) {
    await page.keyboard.press("F6");
    expect(await focusAt(page, shell_grid, part)).toBe("part");
  }
  await page.keyboard.press("F6");
  expect(await focusAt(page, shell_grid)).toBe("grid");
  await page.keyboard.press("Shift+F6");
  expect(await focusAt(page, shell_grid, ".sheetwrite-shell-formula")).toBe("part");
  await page.locator(shell_grid).focus();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Tab");
  expect(await focusAt(page, shell_grid)).not.toMatch(/^(grid|inside)$/);

  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await expect(ribbon).toHaveAttribute("data-mode", "full");
  const editing = page.locator('.sheetwrite-ribbon-group[aria-label="Editing"]');
  await expect(editing).toHaveAttribute("data-size", "large");
  const panel = ribbon.getByRole("tabpanel");
  const full_height = await panel.evaluate((element) => element.getBoundingClientRect().height);

  await page.getByRole("button", { name: "Narrow" }).click();
  await expect(ribbon).toHaveAttribute("data-mode", "compact");
  expect(await panel.evaluate((element) => element.getBoundingClientRect().height)).toBeLessThan(
    full_height,
  );
  // At this width groups fold into dropdowns, and all those shown stay on one
  // row (any that still do not fit fold into More).
  await expect(editing).toHaveAttribute("data-size", "collapsed");
  const rows = await panel.locator(".sheetwrite-ribbon-group").evaluateAll((elements) =>
    elements.flatMap((element) => {
      const box = element.getBoundingClientRect();
      return box.height === 0 ? [] : [Math.round(box.top + box.height / 2)];
    }),
  );
  expect(rows.length).toBeGreaterThan(0);
  expect(Math.max(...rows) - Math.min(...rows)).toBeLessThanOrEqual(2);
  // Editing, the last group, is one of those folded into More.
  await expect(editing).toHaveAttribute("data-overflow", "");
  await panel.getByRole("button", { name: "More groups" }).click();
  await expect(page.getByRole("button", { name: "AutoSum" })).toBeVisible();

  await page.getByRole("button", { name: "Wide" }).click();
  await expect(ribbon).toHaveAttribute("data-mode", "full");
  await expect(editing).toHaveAttribute("data-size", "large");
  // A chosen mode sticks through later width changes.
  await ribbon.getByRole("button", { name: "Compact ribbon" }).click();
  await expect(ribbon).toHaveAttribute("data-mode", "compact");
  await page.getByRole("button", { name: "Narrow" }).click();
  await page.getByRole("button", { name: "Wide" }).click();
  await expect(ribbon).toHaveAttribute("data-mode", "compact");
});

test("on a phone the ribbon arrives at its compact height and follows the site theme", async ({
  page,
}) => {
  // Chromium reports every shift with the elements that moved.
  await page.addInitScript(() => {
    interface LayoutShift extends PerformanceEntry {
      readonly sources: readonly { readonly node: Node | null }[];
    }
    const moved: string[] = [];
    window.__sheetwriteShellShifts = moved;
    new PerformanceObserver((list) => {
      for (const entry of list.getEntries() as LayoutShift[]) {
        for (const { node } of entry.sources) {
          const element = node instanceof Element ? node : (node?.parentElement ?? null);
          if (element?.closest(".sheetwrite-shell")) moved.push(element.className);
        }
      }
    }).observe({ type: "layout-shift", buffered: true });
  });
  await open(page, 390, 844);
  await expect(page.getByRole("region", { name: "Ribbon" })).toHaveAttribute(
    "data-mode",
    "compact",
  );
  // Shifts are reported after the frame that paints them.
  await nextFrames(page);
  expect(await page.evaluate(() => window.__sheetwriteShellShifts)).toEqual([]);

  const panel = page.locator(".sheetwrite-ribbon-panel:not([hidden])");
  const background = () => panel.evaluate((element) => getComputedStyle(element).backgroundColor);
  const backgrounds: string[] = [];
  for (const theme of ["light", "dark"]) {
    await page.evaluate((value) => {
      document.documentElement.dataset.theme = value;
    }, theme);
    await expect.poll(background).not.toBe(backgrounds.at(-1) ?? "");
    backgrounds.push(await background());
    expect(await fitsViewport(page)).toBe(true);
  }
});

test("the Data tab's large Sort labels break between whole phrases @portability", async ({
  page,
}) => {
  await open(page, LARGE_RIBBON_WIDTH);
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Data", exact: true }).click();
  for (const name of ["Sort A to Z", "Sort Z to A"]) {
    const label = ribbon.getByRole("button", { name, exact: true }).locator(".sheetwrite-label");
    // The label's text, line by line, from where each character is drawn.
    const lines = await label.evaluate((element) => {
      const text = element.firstChild;
      const content = text?.textContent ?? "";
      const range = document.createRange();
      const by_top = new Map<number, string>();
      for (let index = 0; index < content.length && text !== null; index += 1) {
        range.setStart(text, index);
        range.setEnd(text, index + 1);
        const top = Math.round(range.getBoundingClientRect().top);
        by_top.set(top, (by_top.get(top) ?? "") + (content[index] ?? ""));
      }
      return [...by_top.values()].map((line) => line.replaceAll("\u00a0", " ").trim());
    });
    expect(lines).toEqual(["Sort", name.slice("Sort ".length)]);
  }
});

test("on a narrow phone the tabs scroll beside the layout buttons, and the full ribbon names a folded group on two lines at most @portability", async ({
  page,
}) => {
  await open(page, 320, 844);
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  const switcher = ribbon.getByRole("button", { name: "Compact ribbon" });
  const home = ribbon.getByRole("tab", { name: "Home", exact: true });
  const view = ribbon.getByRole("tab", { name: "View", exact: true });
  await home.focus();
  await home.press("End");
  await expect(view).toBeFocused();
  const tab = await view.boundingBox();
  const button = await switcher.boundingBox();
  if (tab === null || button === null) throw new Error("The View tab or layout button is hidden");
  expect(tab.x + tab.width).toBeLessThanOrEqual(button.x);
  expect(await fitsViewport(page)).toBe(true);

  if ((await switcher.getAttribute("aria-pressed")) === "true") await switcher.click();
  await expect(ribbon).toHaveAttribute("data-mode", "full");
  for (const width of [320, 390]) {
    await page.setViewportSize({ width, height: 844 });
    const data = ribbon.getByRole("tab", { name: "Data", exact: true });
    if (!(await data.isVisible())) {
      await ribbon.getByRole("button", { name: "More tabs" }).click();
      await page.getByRole("menuitem", { name: "Data", exact: true }).click();
    }
    await expect(data).toHaveAttribute("aria-selected", "true");
    await nextFrames(page);

    const problems = await ribbon.evaluate((element) => {
      const panel = element.querySelector<HTMLElement>(".sheetwrite-ribbon-panel:not([hidden])");
      if (panel === null) return ["no panel"];
      const shown = (node: Element) => node.getClientRects().length > 0;
      const folded = [
        ...panel.querySelectorAll('[data-size="collapsed"] > .sheetwrite-ribbon-group-button'),
      ];
      const captions = [...panel.querySelectorAll(".sheetwrite-ribbon-group-label")].filter(shown);
      const found: string[] = [];
      if (folded.length === 0) found.push("no folded group");
      for (const group_button of folded) {
        const name =
          group_button.getAttribute("aria-label") ??
          group_button.parentElement?.getAttribute("aria-label") ??
          "";
        const label = group_button.querySelector(".sheetwrite-label")?.firstChild;
        const range = document.createRange();
        const tops = new Set<number>();
        const text = label?.textContent ?? "";
        for (let index = 0; index < text.length && label; index += 1) {
          if (/\s/.test(text[index] ?? "")) continue;
          range.setStart(label, index);
          range.setEnd(label, index + 1);
          tops.add(Math.round(range.getBoundingClientRect().top));
        }
        if (tops.size > 2) found.push(`${name}: ${tops.size} lines`);
        const box = group_button.getBoundingClientRect();
        for (const caption of captions) {
          const other = caption.getBoundingClientRect();
          const overlap =
            Math.min(box.right, other.right) - Math.max(box.left, other.left) > 0.5 &&
            Math.min(box.bottom, other.bottom) - Math.max(box.top, other.top) > 0.5;
          if (overlap) found.push(`${name} overlaps the caption ${caption.textContent}`);
        }
        const group = group_button.parentElement?.querySelector(".sheetwrite-ribbon-group-label");
        if (group && shown(group)) found.push(`${name} still shows its caption`);
        if (box.bottom > panel.getBoundingClientRect().bottom + 0.5)
          found.push(`${name} runs past the panel`);
      }
      return found;
    });
    expect(problems, `${width} px`).toEqual([]);
  }
});

test("ribbon commands edit the workbook, AutoSum totals the ledger, and the full and compact ribbons keep tab, menu and toggle keyboard semantics @portability", async ({
  page,
}) => {
  await open(page, LARGE_RIBBON_WIDTH);
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  const switcher = ribbon.getByRole("button", { name: "Compact ribbon" });
  const home = ribbon.getByRole("tab", { name: "Home", exact: true });
  const insert = ribbon.getByRole("tab", { name: "Insert", exact: true });
  const file = ribbon.getByRole("tab", { name: "File", exact: true });
  const bold = ribbon.getByRole("button", { name: "Bold", exact: true });
  const options = page.getByRole("button", { name: "Borders options" });
  const menu = page.getByRole("menu", { name: "Borders", exact: true });
  await expect(ribbon).toHaveAttribute("data-mode", "full");
  // AutoSum from the ribbon totals the ledger, which the summary sheet also totals.
  await select(page, "G50");
  await ribbon.getByRole("button", { name: "AutoSum" }).click();
  await expect(page.getByRole("textbox", { name: "Formula bar" })).toHaveValue("=SUM(G2:G49)");
  const total = await cell(page, "summary", 5, 2);
  expect((await cell(page, "sales", 49, 6)).resolved).toBeCloseTo(Number(total.resolved), 6);

  for (const mode of ["full", "compact"] as const) {
    if (mode === "compact") {
      await switcher.focus();
      await switcher.press("Space");
    }
    await expect(ribbon).toHaveAttribute("data-mode", mode);
    await expect(switcher).toHaveAttribute("aria-pressed", String(mode === "compact"));

    await home.focus();
    await home.press("ArrowRight");
    await expect(insert).toBeFocused();
    await expect(insert).toHaveAttribute("aria-selected", "true");
    // The tab list's Home key goes to its first tab, File.
    await insert.press("Home");
    await expect(file).toBeFocused();
    await file.press("ArrowRight");
    await expect(home).toBeFocused();
    await expect(home).toHaveAttribute("aria-selected", "true");

    // Space on Bold toggles B2's bold: on in the full ribbon, off in the compact one.
    const bolded = mode === "full";
    await select(page, "B2");
    if (!(await bold.isVisible())) {
      await ribbon
        .getByRole("group", { name: "Font", exact: true })
        .getByRole("button", { name: "Font", exact: true })
        .click();
    }
    await bold.focus();
    await bold.press("Space");
    await expect(bold).toHaveAttribute("aria-pressed", String(bolded));
    expect((await cell(page, "sales", 1, 1)).bold).toBe(bolded);

    await options.focus();
    await options.press("ArrowDown");
    await expect(menu.getByRole("menuitem", { name: "Bottom Border", exact: true })).toBeFocused();
    // locator.press refocuses twice without preventScroll. That can scroll
    // WebKit's document and dismiss the fixed menu before the key is sent.
    await page.keyboard.press("ArrowDown");
    await expect(menu.getByRole("menuitem", { name: "Top Border", exact: true })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(menu).not.toBeVisible();
    await expect(options).toBeFocused();
    await expect(options).toHaveAttribute("aria-expanded", "false");
  }
});

test("the Data tab creates a list rule from another sheet and runs the query commands, from the keyboard @portability", async ({
  page,
}) => {
  await open(page);
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await select_range(page, 1, 1, 49, 1);
  await ribbon.getByRole("tab", { name: "Data", exact: true }).click();
  await page.getByRole("button", { name: "Data Validation" }).click();
  const dialog = page.getByRole("dialog", { name: "Data Validation" });
  const allow = dialog.getByLabel("Allow");
  await expect(allow).toBeFocused();
  // Typeahead: "l" opens the list on List, and Enter chooses it.
  await page.keyboard.press("l");
  await page.keyboard.press("Enter");
  await expect(allow).toHaveText("List");
  // The Summary sheet lists the four regions in A2:A5.
  await dialog.getByLabel("Source").fill("=Summary!$A$2:$A$5");
  await dialog.getByRole("tab", { name: "Settings" }).focus();
  await page.keyboard.press("ArrowRight");
  await expect(dialog.getByRole("tab", { name: "Input Message" })).toBeFocused();
  await dialog.getByRole("tabpanel", { name: "Input Message" }).getByLabel("Title").fill("Region");
  await page.keyboard.press("Enter");
  await expect(dialog).toHaveCount(0);
  const rules = await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    return grid?.store.getWorkbook().sheets.find((sheet) => sheet.id === grid.getActiveSheet())
      ?.validationRules;
  });
  expect(rules).toEqual([
    expect.objectContaining({
      condition: { kind: "list", source: "=Summary!$A$2:$A$5" },
      inputTitle: "Region",
    }),
  ]);
  await select_range(page, 1, 1);
  await page.keyboard.press("Alt+ArrowDown");
  await expect(page.getByRole("listbox").getByRole("option")).toHaveText([
    "North",
    "South",
    "East",
    "West",
  ]);
  await page.keyboard.press("Escape");

  // The session connects after the shell is shown and loads the saved query's table.
  await expect.poll(async () => (await cell(page, "targets", 1, 0)).resolved).toBe("North");
  expect((await cell(page, "targets", 4, 0)).resolved).toBeNull();
  const refresh_all = ribbon.getByRole("button", { name: "Refresh All", exact: true });
  await refresh_all.focus();
  await refresh_all.press("Enter");
  const status = page.locator(".sheetwrite-notice-message").last();
  await expect(status).toHaveText("Queries refreshed.");
  const queries = ribbon.getByRole("button", { name: "Queries & Connections", exact: true });
  await queries.focus();
  await queries.press("Enter");
  const panel = page.locator(".sheetwrite-panel");
  await expect(panel.getByText("Regional targets", { exact: true })).toBeVisible();
  await expect(panel.getByRole("button", { name: "Refresh All", exact: true })).toBeVisible();
  await ribbon.getByRole("button", { name: "Get Data", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "Name", exact: true })).toBeFocused();
  // A read-only grid keeps the commands, and the refresh reports the rejected write.
  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.setReadOnly(true));
  await refresh_all.click();
  await expect(status).not.toHaveText(/Queries refreshed\.|Refreshing queries/u);
});

test("sheet keys after a tab click, the name box on a filtered row, and Shift+F11 @portability", async ({
  page,
}) => {
  await open(page);
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  const formula_bar = page.getByRole("textbox", { name: "Formula bar" });
  const shown = () =>
    page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const workbook = grid?.store.getWorkbook();
      const active = workbook?.sheets.find((sheet) => sheet.id === grid?.getActiveSheet());
      return {
        sheet: active?.name,
        c5: grid?.store.getCell({ sheet: "sales", row: 4, col: 2 }).resolved,
      };
    });

  await select(page, "C5");
  await page.keyboard.type("Zed");
  await page.keyboard.press("Enter");
  await expect.poll(shown).toEqual({ sheet: "Sales", c5: "Zed" });
  // The clicked sheet shows A1 and takes the keys; undo and redo show the
  // sheet they change, as in Excel.
  await page.getByRole("tab", { name: "Summary sheet" }).click();
  await expect(name_box).toHaveValue("A1");
  await page.keyboard.press("Control+Z");
  await expect.poll(shown).toEqual({ sheet: "Sales", c5: "Devon" });
  await expect(name_box).toHaveValue("C5");
  await page.getByRole("tab", { name: "Summary sheet" }).click();
  await page.keyboard.press("Control+Y");
  await expect.poll(shown).toEqual({ sheet: "Sales", c5: "Zed" });
  await expect(name_box).toHaveValue("C5");

  // Keep only the orders of 1/2/2026: sheet rows 3 to 49 hide. The name box
  // still goes to C5, and typing edits the hidden cell in the formula bar.
  await select(page, "A1");
  await page.keyboard.press("ControlOrMeta+Shift+L");
  await page.evaluate(() => {
    window.__sheetwriteSpreadsheetGrid?.setColumnFilter(0, { kind: "values", values: [46024] });
  });
  await select(page, "C5");
  await expect(name_box).not.toHaveAttribute("aria-invalid", "true");
  await expect(name_box).toHaveValue("C5");
  await expect(formula_bar).toHaveValue("Zed");
  await page.keyboard.type("Zoe");
  await expect(formula_bar).toBeFocused();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await shown()).c5).toBe("Zoe");
  // Down goes to the next row that shows: the empty row below the orders.
  await select(page, "C5");
  await page.keyboard.press("ArrowDown");
  await expect(name_box).toHaveValue("C50");

  // Shift+F11 inserts Excel's SheetN before the active sheet, the add button after it.
  const sheets = () =>
    page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const workbook = grid?.store.getWorkbook();
      const active = workbook?.sheets.find((sheet) => sheet.id === grid?.getActiveSheet());
      return { names: workbook?.sheets.map((sheet) => sheet.name), active: active?.name };
    });
  await select(page, "A1");
  await page.keyboard.press("Shift+F11");
  await expect
    .poll(sheets)
    .toEqual({ names: ["Sheet4", "Sales", "Summary", "Targets"], active: "Sheet4" });
  await page.getByRole("button", { name: "Add sheet", exact: true }).click();
  await expect
    .poll(sheets)
    .toEqual({ names: ["Sheet4", "Sheet5", "Sales", "Summary", "Targets"], active: "Sheet5" });
  // An empty sheet with columns A to Z: the name box takes Z1.
  await select(page, "Z1");
  await expect(name_box).not.toHaveAttribute("aria-invalid", "true");
});

test("the cell editor and the formula bar: result preview, one shared draft, multi-line source, AutoComplete and validation lists, validation alerts @portability", async ({
  page,
  browserName: browser_name,
}) => {
  await open(page);
  const bar = page.getByRole("textbox", { name: "Formula bar" });
  const cell_editor = page.locator("textarea.sheetwrite-editor");
  const formula_in_g3 = () =>
    page.evaluate(() =>
      window.__sheetwriteSpreadsheetGrid?.store.getFormula({ sheet: "sales", row: 2, col: 6 }),
    );

  // Formula help previews the result while typing and leaves the cell
  // unchanged. G3 holds =E3*F3; typing replaces it in the editor only.
  await select(page, "G3");
  const stored_formula = await formula_in_g3();
  await page.keyboard.type("=E3*F3+0");
  const preview = page.locator(".sheetwrite-formula-preview");
  await expect(preview).toHaveText("= 719.91");
  await expect(cell_editor).toHaveAttribute(
    "aria-describedby",
    new RegExp(`\\b${(await preview.getAttribute("id")) ?? "missing"}\\b`),
  );
  // An unfinished formula has no preview; its error waits in the guide.
  await cell_editor.fill("=ROUND(E3*F3,");
  await expect(preview).toHaveText("");
  await cell_editor.fill("=SEQUENCE(2,3,5)");
  await expect(preview).toHaveText("= 5 … (2 × 3 array)");
  await cell_editor.fill("=E3*RAND()");
  await expect(preview).toHaveText(/^No preview/u);
  await cell_editor.press("Escape");
  await expect(cell_editor).toHaveCount(0);
  expect(await formula_in_g3()).toBe(stored_formula);

  // The formula bar follows every keystroke in the cell editor, and Escape restores both.
  await select(page, "G3");
  const stored_text = await bar.inputValue();
  await page.keyboard.type("=SU");
  await expect(cell_editor).toBeFocused();
  await expect(bar).toHaveValue("=SU");
  await page.keyboard.type("M(1,");
  await expect(bar).toHaveValue("=SUM(1,");
  await page.keyboard.press("Alt+Enter");
  await page.keyboard.type("2)");
  await expect(bar).toHaveValue("=SUM(1,\n2)");
  await page.keyboard.press("Backspace");
  await expect(bar).toHaveValue("=SUM(1,\n2");
  await page.keyboard.press("Escape");
  await expect(cell_editor).toHaveCount(0);
  await expect(bar).toHaveValue(stored_text);

  // The cell shows every keystroke typed in the formula bar; moving into the
  // cell editor keeps the edit, and Enter in the bar commits it and moves down.
  await select(page, "G4");
  await bar.click();
  await bar.press("ControlOrMeta+a");
  await page.keyboard.type("Draft");
  await expect(cell_editor).toHaveValue("Draft");
  await expect(bar).toBeFocused();
  await page.keyboard.type(" text");
  await expect(cell_editor).toHaveValue("Draft text");
  await cell_editor.click();
  await expect(cell_editor).toBeFocused();
  await page.keyboard.press(LINE_END);
  await page.keyboard.type("!");
  await expect(bar).toHaveValue("Draft text!");
  await bar.click();
  await page.keyboard.press("Enter");
  await expect(cell_editor).toHaveCount(0);
  await expect(page.getByRole("combobox", { name: "Cell reference" })).toHaveValue("G5");
  await select(page, "G4");
  await expect(bar).toHaveValue("Draft text!");

  // Formula help: the function list, the argument guide and the coloured layer.
  const source = "=ROUND(\nSUM(A1:A3),\n2)";
  const guide = page.getByRole("status").filter({ hasText: "ROUND(" });
  const formula_list = page.getByRole("listbox", { name: "Formula AutoComplete" });
  const mirror = page.locator(".sheetwrite-formula-mirror");

  // The cell editor lists functions; a real Enter picks one without a line
  // break, and the help follows the arguments.
  await select(page, "G3");
  await page.keyboard.type("=ROU");
  await expect(formula_list.getByRole("option", { name: "ROUND", exact: true })).toBeVisible();
  await expect(cell_editor).toHaveAttribute(
    "aria-controls",
    (await formula_list.getAttribute("id")) ?? "",
  );
  await page.keyboard.press("Enter");
  await expect(cell_editor).toHaveValue("=ROUND(");
  await expect(formula_list).toHaveCount(0);
  await expect(guide.locator("strong")).toHaveText("number");
  await page.keyboard.type("A1:A3, ");
  await expect(guide.locator("strong")).toHaveText("num_digits");
  await page.keyboard.type("2");
  await page.keyboard.press("Enter");
  await expect(cell_editor).toHaveCount(0);

  // Each formula editor inserts lines, keeps its help and coloured layer
  // aligned, and commits the multi-line source.
  for (const [kind, editor] of [
    ["cell", cell_editor],
    ["bar", bar],
  ] as const) {
    // F2 opens Edit mode, where arrow keys move the caret instead of committing.
    await select(page, "G3");
    if (kind === "cell") await page.keyboard.press("F2");
    await editor.fill("=ROUND(");
    const initial_height = await editor.evaluate((field) => field.getBoundingClientRect().height);
    await expect(guide.locator("strong")).toHaveText("number");
    await editor.press("Alt+Enter");
    await expect(editor).toHaveValue("=ROUND(\n");
    await expect(editor).toBeFocused();
    await expect(editor).toHaveAttribute("aria-multiline", "true");
    expect(await editor.evaluate((field) => field.getBoundingClientRect().height)).toBeGreaterThan(
      initial_height,
    );
    expect(await editor.getAttribute("role")).not.toBe("combobox");
    await page.keyboard.type("SUM");
    await expect(formula_list.getByRole("option", { name: "SUM", exact: true })).toBeVisible();
    // Alt+Enter must not accept the open completion.
    await editor.press("Alt+Enter");
    await expect(editor).toHaveValue("=ROUND(\nSUM\n");
    await page.keyboard.press("Backspace");
    await expect(formula_list.getByRole("option", { name: "SUM", exact: true })).toBeVisible();
    await editor.press("Tab");
    await expect(editor).toHaveValue("=ROUND(\nSUM(");
    await page.keyboard.type("A1:A3),");
    await editor.press("Alt+Enter");
    await page.keyboard.type("2)");
    await page.keyboard.press("ArrowLeft");
    await expect(guide.locator("strong")).toHaveText("num_digits");
    await expect(mirror).toHaveText(source);
    const geometry = await editor.evaluate((field) => {
      const layer = document.querySelector(".sheetwrite-formula-mirror");
      if (!layer) throw new Error("Formula text mirror is missing");
      const editor_box = field.getBoundingClientRect();
      const layer_box = layer.getBoundingClientRect();
      const reference = [...layer.querySelectorAll("span")].find(
        (span) => span.textContent === "A1:A3",
      );
      if (!reference) throw new Error("Coloured reference is missing");
      return {
        editor: [editor_box.x, editor_box.y, editor_box.width, editor_box.height],
        mirror: [layer_box.x, layer_box.y, layer_box.width, layer_box.height],
        lineHeight: getComputedStyle(field).lineHeight,
        mirrorLineHeight: getComputedStyle(layer).lineHeight,
        referenceY: reference.getBoundingClientRect().y,
        referenceColor: reference.style.color,
      };
    });
    expect(geometry.mirror).toEqual(geometry.editor);
    expect(geometry.mirrorLineHeight).toBe(geometry.lineHeight);
    expect(geometry.referenceY).toBeGreaterThan(geometry.editor[1] ?? 0);
    expect(geometry.referenceColor).not.toBe("");
    await editor.press("Enter");
    await expect.poll(formula_in_g3).toBe(source);
    // Reopening retains line breaks; removing them shrinks the editor again.
    await select(page, "G3");
    if (kind === "cell") await page.keyboard.press("F2");
    await expect(editor).toHaveValue(source);
    // A selection is replaced, not surrounded, when inserting a line.
    await editor.focus();
    await editor.evaluate((field) => {
      if (!(field instanceof HTMLTextAreaElement))
        throw new Error("Formula editor is not a textarea");
      const digit = field.value.lastIndexOf("2");
      field.setSelectionRange(digit, digit + 1);
    });
    await editor.press("Alt+Enter");
    await expect(editor).toHaveValue("=ROUND(\nSUM(A1:A3),\n\n)");
    // Long drafts stay bounded and their coloured layer follows vertical scroll.
    await editor.fill(`=SUM(\n${Array.from({ length: 12 }, () => "1,").join("\n")}\n2)`);
    await editor.evaluate((field) => {
      field.scrollTop = field.scrollHeight;
    });
    await expect
      .poll(() =>
        editor.evaluate((field) => {
          const layer = document.querySelector(".sheetwrite-formula-mirror");
          return field.scrollTop > 0 && layer?.scrollTop === field.scrollTop;
        }),
      )
      .toBe(true);
    await editor.fill("=42");
    expect(await editor.evaluate((field) => field.getBoundingClientRect().height)).toBe(
      initial_height,
    );
    await editor.press("Escape");
    expect(await formula_in_g3()).toBe(source);
  }

  // A long line scrolls with the caret, as in Excel: the cell editor shows no
  // horizontal scrollbar, so it stays one cell high and is sized without
  // reading its layout. The editor grows over the cells beside it up to the
  // grid's edge, so the line is wider than the whole grid.
  await select(page, "G3");
  await page.keyboard.press("F2");
  await cell_editor.fill("Short");
  const one_line_height = await cell_editor.evaluate(
    (field) => field.getBoundingClientRect().height,
  );
  await cell_editor.fill("A line far wider than its cell ".repeat(16));
  await cell_editor.press("End");
  // Typing reveals the caret in every engine; WebKit does not scroll for End alone.
  await page.keyboard.type(".");
  const long_line = await cell_editor.evaluate((field) => ({
    overflowX: getComputedStyle(field).overflowX,
    height: field.getBoundingClientRect().height,
  }));
  expect(long_line).toEqual({ overflowX: "hidden", height: one_line_height });
  await expect.poll(() => cell_editor.evaluate((field) => field.scrollLeft > 0)).toBe(true);
  await cell_editor.press("Escape");
  expect(await formula_in_g3()).toBe(source);

  // F2 on a cell holding a line wider than the grid opens with the caret at
  // the end in view, in every engine. G4 is this test's scratch cell.
  const long_entry = "A stored line far wider than its cell ".repeat(12).trim();
  await select(page, "G4");
  await page.keyboard.press("F2");
  await cell_editor.fill(long_entry);
  await cell_editor.press("Enter");
  await expect(cell_editor).toHaveCount(0);
  await select(page, "G4");
  await page.keyboard.press("F2");
  await expect(cell_editor).toHaveValue(long_entry);
  const opened = await cell_editor.evaluate((field) => {
    if (!(field instanceof HTMLTextAreaElement))
      throw new Error("The cell editor is not a textarea");
    return {
      caretAtEnd: field.selectionStart === field.value.length,
      endInView: field.scrollLeft >= field.scrollWidth - field.clientWidth - 2,
      scrolled: field.scrollLeft > 0,
    };
  });
  expect(opened).toEqual({ caretAtEnd: true, endInView: true, scrolled: true });
  await cell_editor.press("Escape");

  // Pick From Drop-down List under the Region column, with the real Alt (Option
  // on a Mac) and arrow keys; the header is a text entry too, as in Excel.
  await select(page, "B50");
  await page.keyboard.press("Alt+ArrowDown");
  const pick = page.getByRole("listbox", { name: "Pick From Drop-down List" });
  await expect(pick.getByRole("option")).toHaveText(["East", "North", "Region", "South", "West"]);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(pick).toHaveCount(0);
  await expect.poll(async () => (await cell(page, "sales", 49, 1)).resolved).toBe("North");
  // B50 is the sheet's last row. With Northeast there, two entries begin "Nor"
  // for B49: AutoComplete lists them and completes nothing inline.
  await select(page, "B50");
  await page.keyboard.type("Northeast");
  await page.keyboard.press("Enter");
  await select(page, "B49");
  await page.keyboard.type("Nor");
  const listed = page.getByRole("listbox", { name: "AutoComplete" });
  await expect(listed.getByRole("option")).toHaveText(["North", "Northeast"]);
  await expect(cell_editor).toHaveValue("Nor");
  await page.keyboard.press("Alt+ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await cell(page, "sales", 48, 1)).resolved).toBe("Northeast");

  // Data validation: Excel's error alerts and a list cell's dropdown, with
  // each engine's real focus order, give the grid its focus back.
  const grid_host = page.locator(".sheetwrite").first();
  // The name box scrolls B10 back on screen, where its input message shows.
  await select(page, "B10");
  // Stop: Retry is focused, Tab and Shift+Tab move inside the alert, Enter
  // retries in the cell editor, and Escape cancels the entry.
  await region_rule(page, { inputTitle: "Region", inputMessage: "Pick a sales region." });
  await expect(page.locator(".sheetwrite-input-message")).toHaveText("RegionPick a sales region.");
  const before = await region_at_b10(page);
  await page.keyboard.type('="Nowhere"');
  await page.keyboard.press("Enter");
  const stop = page.getByRole("alertdialog", { name: "Data Validation" });
  await expect(stop).toContainText(
    "This value doesn't match the data validation restrictions defined for this cell.",
  );
  await expect(stop.getByRole("button", { name: "Retry" })).toBeFocused();
  await page.keyboard.press(tabKey(browser_name));
  await expect(stop.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press(`Shift+${tabKey(browser_name)}`);
  await page.keyboard.press("Enter");
  await expect(stop).toHaveCount(0);
  await expect(cell_editor).toBeFocused();
  await expect(cell_editor).toHaveValue('="Nowhere"');
  await page.keyboard.press("Enter");
  await expect(stop).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(stop).toHaveCount(0);
  await expect(grid_host).toBeFocused();
  expect(await region_at_b10(page)).toEqual(before);

  // Warning: No is focused, and Yes keeps the entry; Information: OK keeps it.
  await region_rule(page, { policy: "warn", errorTitle: "Region", helpText: "Not a region." });
  await page.keyboard.type("Nowhere");
  await page.keyboard.press("Enter");
  const warning = page.getByRole("alertdialog", { name: "Region" });
  await expect(warning).toContainText("Not a region.Continue?");
  await expect(warning.getByRole("button", { name: "No" })).toBeFocused();
  await warning.getByRole("button", { name: "Yes" }).click();
  await expect(warning).toHaveCount(0);
  expect(await region_at_b10(page)).toBe("Nowhere");
  await region_rule(page, { policy: "warn", errorStyle: "information" });
  await page.keyboard.type("Elsewhere");
  await page.keyboard.press("Enter");
  const information = page.getByRole("alertdialog", { name: "Data Validation" });
  await expect(information.getByRole("button", { name: "OK" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(information).toHaveCount(0);
  expect(await region_at_b10(page)).toBe("Elsewhere");

  // A list cell: a pointer press on its arrow opens the list, Escape closes
  // it, typing filters it, and Alt+Down then Tab opens and closes it.
  await region_rule(page, {
    condition: {
      kind: "list",
      values: ["North", "South", "East", "West", "North-East", "South-West"],
    },
  });
  const arrow = page.locator(".sheetwrite-list-button");
  await expect(arrow).toBeVisible();
  // The overlay paints the arrow on the next frames after the selection moved;
  // read its box once two frames show it in the same place.
  const arrow_box = await settled_box(page, arrow);
  if (!arrow_box) throw new Error("expected the dropdown arrow");
  await page.mouse.click(arrow_box.x + arrow_box.width / 2, arrow_box.y + arrow_box.height / 2);
  const choices = page.getByRole("listbox");
  await expect(choices.getByRole("option")).toHaveCount(6);
  await page.keyboard.press("Escape");
  await expect(choices).toHaveCount(0);
  await expect(grid_host).toBeFocused();
  await page.keyboard.type("we");
  const combobox = page.locator(".sheetwrite-validation-input");
  await expect(combobox).toBeFocused();
  await expect(combobox).toHaveValue("we");
  await expect(choices.getByRole("option")).toHaveText(["West", "South-West"]);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(choices).toHaveCount(0);
  expect(await region_at_b10(page)).toBe("South-West");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Alt+ArrowDown");
  await expect(choices.getByRole("option")).toHaveCount(6);
  await page.keyboard.press("Tab");
  await expect(choices).toHaveCount(0);

  // On the last row in view the list opens upwards, and stays there while typing filters it.
  await page.keyboard.press("ArrowLeft");
  for (let row = 10; row < 50; row++) await page.keyboard.press("ArrowDown");
  const last_row = await settled_box(page, arrow);
  if (!last_row) throw new Error("expected the dropdown arrow");
  await page.keyboard.press("Alt+ArrowDown");
  await expect(choices.getByRole("option")).toHaveCount(6);
  const over = await choices.boundingBox();
  expect((over?.y ?? 0) + (over?.height ?? 0)).toBeLessThanOrEqual(last_row.y + 1);
  await page.keyboard.type("we");
  await expect(choices.getByRole("option")).toHaveCount(2);
  const typed = await combobox.boundingBox();
  const filtered = await choices.boundingBox();
  // The box covers the cell: it ends where the arrow does.
  const typed_end = (typed?.y ?? 0) + (typed?.height ?? 0);
  expect(Math.abs(typed_end - last_row.y - last_row.height)).toBeLessThanOrEqual(1);
  expect((filtered?.y ?? 0) + (filtered?.height ?? 0)).toBeLessThanOrEqual(last_row.y + 1);

  // So does the help of a formula.
  await page.keyboard.press("Escape");
  await expect(grid_host).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.type("=SUM(");
  const help = await settled_box(page, page.locator(".sheetwrite-formula-guide"));
  expect((help?.y ?? 0) + (help?.height ?? 0)).toBeLessThanOrEqual(last_row.y + 1);
});

test("Excel's keys reach the grid and its dialogs: cut and paste, formats, hide, merge, Paste Special, Find, shortcuts @portability", async ({
  page,
  browserName: browser_name,
}) => {
  // Playwright grants Chromium both clipboard permissions and WebKit the read
  // one; Firefox lets a page use the clipboard after a key press.
  const permissions: Record<string, string[]> = {
    chromium: ["clipboard-read", "clipboard-write"],
    webkit: ["clipboard-read"],
  };
  await page.context().grantPermissions(permissions[browser_name] ?? []);
  await open(page);
  const grid = page.locator(".sheetwrite").first();
  /** The workbook state each step checks, on the active sheet. */
  const sheet_state = () =>
    page.evaluate(() => {
      const shown = window.__sheetwriteSpreadsheetGrid;
      if (!shown) throw new Error("The spreadsheet showcase has not published its grid");
      const sheet = shown.getActiveSheet();
      const value = (row: number, col: number) => shown.store.getCell({ sheet, row, col }).resolved;
      const meta = shown.store.getWorkbook().sheets.find((candidate) => candidate.id === sheet);
      return {
        moved: { source: [value(2, 0), value(3, 0)], target: [value(2, 3), value(3, 3)] },
        movedFormula: shown.store.getFormula({ sheet, row: 2, col: 2 }),
        format: shown.store.getCell({ sheet, row: 5, col: 0 }).style?.numberFormat ?? null,
        rows: [...shown.hiddenRows()],
        columns: [...shown.hiddenColumns()],
        merges: (meta?.merges ?? []).filter((merge) => merge.r0 === 5).length,
        covered: value(5, 1),
        added: [value(39, 2), value(40, 2)],
      };
    });
  await page.evaluate(() => {
    const shown = window.__sheetwriteSpreadsheetGrid;
    if (!shown) throw new Error("The spreadsheet showcase has not published its grid");
    const sheet = shown.getActiveSheet();
    const literal = (row: number, col: number, value: number | string) => ({
      op: "set" as const,
      addr: { sheet, row, col },
      value: { kind: "literal" as const, value },
    });
    shown.applyTransaction({
      patches: [
        literal(2, 0, 10),
        literal(3, 0, 20),
        { op: "set", addr: { sheet, row: 2, col: 2 }, value: { kind: "formula", src: "=A3+A4" } },
        literal(5, 0, 1234.5),
        literal(5, 1, "m2"),
        literal(39, 0, 10),
        literal(40, 0, 20),
        literal(39, 2, 1),
        literal(40, 2, 2),
      ],
    });
  });

  // Cut and paste moves the cells and the references to them in every engine;
  // Firefox and WebKit keep only plain text and HTML on the clipboard.
  // https://support.microsoft.com/en-us/office/move-or-copy-cells-and-cell-contents-803d65eb-6a3e-4534-8c6f-ff12d1c4139e
  await select_range(page, 2, 0, 3, 0);
  await page.keyboard.press("ControlOrMeta+x");
  await expect(page.locator("[data-sheetwrite-cut]").first()).toBeVisible();
  expect((await sheet_state()).moved.source).toEqual([10, 20]);
  await select_range(page, 2, 3);
  await page.keyboard.press("ControlOrMeta+v");
  await expect
    .poll(
      async () => {
        const { moved, movedFormula: moved_formula } = await sheet_state();
        return { ...moved, movedFormula: moved_formula };
      },
      { timeout: 15_000 },
    )
    .toEqual({ source: [null, null], target: [10, 20], movedFormula: "=D3+D4" });
  await expect(page.locator("[data-sheetwrite-cut]")).toHaveCount(0);

  // Format, hide and unhide keys.
  await select_range(page, 5, 0);
  await page.keyboard.press("Control+Shift+Digit4");
  const currency = { code: "$#,##0.00_);($#,##0.00)" };
  await expect.poll(async () => (await sheet_state()).format).toEqual(currency);
  await page.keyboard.press("Control+Shift+Backquote");
  await expect.poll(async () => (await sheet_state()).format).toEqual({ code: "General" });
  await page.keyboard.press("Control+Digit9");
  await expect.poll(async () => (await sheet_state()).rows).toEqual([5]);
  await select_range(page, 4, 0, 6, 0);
  await page.keyboard.press("Control+Shift+Digit9");
  await expect.poll(async () => (await sheet_state()).rows).toEqual([]);
  await select_range(page, 5, 1);
  await page.keyboard.press("Control+Digit0");
  await expect.poll(async () => (await sheet_state()).columns).toEqual([1]);
  await select_range(page, 5, 0, 5, 2);
  await page.keyboard.press("Control+Shift+Digit0");
  await expect.poll(async () => (await sheet_state()).columns).toEqual([]);

  // Insert, Delete and Format Cells open centred and give the grid its focus back.
  for (const [key, name] of [
    ["Control+Shift+Equal", "Insert"],
    ["Control+Minus", "Delete"],
    ["Control+Digit1", "Format Cells"],
  ] as const) {
    await select_range(page, 5, 0, 5, 1);
    await page.keyboard.press(key);
    const dialog = page.getByRole("dialog", { name, exact: true });
    await expect(dialog).toBeVisible();
    await expect_centred(page, dialog);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(grid).toBeFocused();
  }

  // Merging cells that hold two values warns first and lists them: Merge is
  // focused, Tab cycles inside the alert through its header's Close, Escape
  // cancels and Enter merges.
  await select_range(page, 5, 0, 5, 1);
  await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.actions.mergeAndCenter({ ask: true }),
  );
  const warning = page.getByRole("alertdialog", { name: "Merge Cells" });
  await expect_centred(page, warning);
  await expect(warning).toContainText(
    "Merging cells only keeps the upper-left value and discards other values. This value will be discarded:",
  );
  await expect(warning.getByRole("listitem")).toHaveText(["B6: m2"]);
  const ok = warning.getByRole("button", { name: "Merge", exact: true });
  const cancel = warning.getByRole("button", { name: "Cancel" });
  const close = warning.getByRole("button", { name: "Close Merge Cells" });
  const tab = tabKey(browser_name);
  await expect(ok).toBeFocused();
  await page.keyboard.press(tab);
  await expect(cancel).toBeFocused();
  await page.keyboard.press(tab);
  await expect(close).toBeFocused();
  await page.keyboard.press(tab);
  await expect(ok).toBeFocused();
  await page.keyboard.press(`Shift+${tab}`);
  await expect(close).toBeFocused();
  await page.keyboard.press(`Shift+${tab}`);
  await expect(cancel).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(warning).toHaveCount(0);
  await expect(grid).toBeFocused();
  expect(await sheet_state()).toMatchObject({ merges: 0, covered: "m2" });
  await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.actions.mergeAndCenter({ ask: true }),
  );
  await expect(ok).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(warning).toHaveCount(0);
  await expect.poll(async () => (await sheet_state()).merges).toBe(1);
  expect((await sheet_state()).covered).toBeNull();

  // Ctrl+Alt+V opens Paste Special, whose letter keys choose.
  // https://support.microsoft.com/en-us/excel/paste-options
  await select_range(page, 39, 0, 40, 0);
  await page.keyboard.press("Control+Alt+KeyV");
  const paste_special = page.getByRole("dialog", { name: "Paste Special" });
  const all = paste_special.getByRole("radio", { name: "All", exact: true });
  await expect(all).toBeFocused();
  await expect(all).toBeChecked();
  await page.keyboard.press("v");
  await expect(paste_special.getByRole("radio", { name: "Values", exact: true })).toBeChecked();
  await page.keyboard.press("d");
  await expect(paste_special.getByRole("radio", { name: "Add", exact: true })).toBeChecked();
  await page.keyboard.press("e");
  await expect(paste_special.getByRole("checkbox", { name: "Transpose" })).toBeChecked();
  // Formats has no operation, as in Excel.
  await page.keyboard.press("t");
  await expect(paste_special.getByRole("radio", { name: "Formats", exact: true })).toBeChecked();
  await expect(paste_special.getByRole("radio", { name: "Add", exact: true })).toBeDisabled();
  await expect(paste_special.getByRole("radio", { name: "None", exact: true })).toBeChecked();
  await expect(paste_special.getByRole("button", { name: "Paste Link" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(paste_special).toHaveCount(0);
  await expect(grid).toBeFocused();

  // The context menu's Paste Options row: Up and Down treat the row as one
  // stop, Left and Right move inside it, and Paste Special… opens the dialog.
  const scroller = await page.locator(".sheetwrite-scroller").first().boundingBox();
  if (!scroller) throw new Error("Missing grid scroller");
  await page.mouse.click(scroller.x + 120, scroller.y + 120, { button: "right" });
  const menu = page.locator(".sheetwrite-context-menu").first();
  const paste_options = menu.getByRole("group", { name: "Paste Options" });
  for (const name of ["Paste", "Values", "Formulas", "Transpose", "Formatting", "Paste Link"]) {
    await expect(paste_options.getByRole("menuitem", { name, exact: true })).toBeVisible();
  }
  await menu.getByRole("menuitem", { name: "Copy" }).focus();
  await page.keyboard.press("ArrowDown");
  await expect(paste_options.getByRole("menuitem", { name: "Paste", exact: true })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await expect(paste_options.getByRole("menuitem", { name: "Values", exact: true })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(menu.getByRole("menuitem", { name: /^Paste Special…/ })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(paste_special).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(paste_special).toHaveCount(0);

  // Paste Special adds the copied values, read from the real clipboard after
  // OK. Only Chromium grants this page clipboard read without a gesture.
  if (browser_name === "chromium") {
    await select_range(page, 39, 0, 40, 0);
    await page.keyboard.press("Control+c");
    await expect
      .poll(() => page.evaluate(() => navigator.clipboard.readText()), { timeout: 15_000 })
      .toContain("10");
    await select_range(page, 39, 2);
    await page.keyboard.press("Control+Alt+KeyV");
    await expect(paste_special).toBeVisible();
    await page.keyboard.press("v");
    await page.keyboard.press("d");
    await expect(paste_special.getByRole("radio", { name: "Add", exact: true })).toBeChecked();
    await paste_special.getByRole("button", { name: "OK" }).click();
    await expect(paste_special).toHaveCount(0);
    await expect
      .poll(async () => (await sheet_state()).added, { timeout: 15_000 })
      .toEqual([11, 22]);
  }

  // Format Cells fits a short or narrow window: its body scrolls, and OK and
  // Cancel stay in view. On a phone it is a sheet on the bottom edge, the
  // full width; elsewhere it is centred.
  for (const viewport of [
    { width: 390, height: 844 },
    { width: 1_280, height: 400 },
  ]) {
    await page.setViewportSize(viewport);
    await select_range(page, 1, 6);
    await page.keyboard.press("Control+Digit1");
    const dialog = page.getByRole("dialog", { name: "Format Cells", exact: true });
    await expect(dialog).toBeVisible();
    const box = await dialog.boundingBox();
    if (!box) throw new Error("Format Cells must have a box");
    if (viewport.width < 600) {
      // The sheet spans the window, reaching over a classic scroll bar's
      // gutter as a centred dialog does.
      expect(box.width).toBeCloseTo(viewport.width, 0);
      expect(box.y + box.height).toBeCloseTo(viewport.height, 0);
    } else {
      await expect_centred(page, dialog);
    }
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(viewport.width);
    expect(box.y + box.height).toBeLessThanOrEqual(viewport.height + 0.5);
    for (const name of ["OK", "Cancel"]) {
      const button = dialog.getByRole("button", { name, exact: true });
      await expect(button).toBeInViewport({ ratio: 1 });
      const button_box = await button.boundingBox();
      if (!button_box) throw new Error(`${name} must have a box`);
      expect(button_box.y + button_box.height).toBeLessThanOrEqual(box.y + box.height);
    }
    await dialog.getByRole("button", { name: "OK", exact: true }).click();
    await expect(dialog).toHaveCount(0);
  }
  // Its resize event must arrive before Find's Within list opens, or it closes the list.
  await resizeViewport(page, { width: 1_600, height: 900 });

  // Find's Options and Find All search the workbook from Excel's Alt access
  // keys (Option on a Mac), and a result goes to its sheet.
  const second = await page.evaluate(() => {
    const shown = window.__sheetwriteSpreadsheetGrid;
    if (!shown) throw new Error("The spreadsheet showcase has not published its grid");
    const [first = "", other = ""] = shown.store
      .getWorkbook()
      .sheets.filter((sheet) => (sheet.visibility ?? "visible") === "visible")
      .map((sheet) => sheet.id);
    shown.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: first, row: 0, col: 0 },
          value: { kind: "literal", value: "zq-marker" },
        },
        {
          op: "set",
          addr: { sheet: other, row: 1, col: 1 },
          value: { kind: "literal", value: "ZQ-MARKER" },
        },
      ],
    });
    shown.setActiveSheet(first);
    shown.setSelection({ kind: "cell", addr: { sheet: first, row: 3, col: 3 } });
    return other;
  });
  await grid.focus();
  await page.keyboard.press("ControlOrMeta+f");
  const find = page.getByRole("textbox", { name: "Find in sheet" });
  await expect(find).toBeFocused();
  await find.fill("zq-marker");
  const count = page.locator(".sheetwrite-find-count");
  await expect(count).toHaveText("1 of 1");
  // Alt+H shows the options and focuses Within, as in Excel's dialog.
  await page.keyboard.press("Alt+h");
  const within = page.getByRole("combobox", { name: "Within" });
  await expect(within).toBeFocused();
  await page.keyboard.press("Alt+ArrowDown");
  await page.keyboard.press("End");
  await page.keyboard.press("Enter");
  await expect(within).toHaveText("Workbook");
  await expect(count).toHaveText(/ of 2$/);
  // Alt+C ticks Match case: only the lower-case marker is left.
  await page.keyboard.press("Alt+c");
  await expect(count).toHaveText("1 of 1");
  await page.keyboard.press("Alt+c");
  await expect(count).toHaveText(/ of 2$/);
  await page.keyboard.press("Alt+i");
  const results = page.getByRole("listbox", { name: "Find all results" });
  await expect(results.getByRole("option")).toHaveCount(2);
  await expect(
    page.locator(".sheetwrite-find-all-results .sheetwrite-find-results-status"),
  ).toHaveText("2 cells found");
  await results.getByRole("option").nth(1).click();
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getActiveSheet()))
    .toBe(second);
  expect(await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getSelection())).toEqual({
    kind: "cell",
    addr: { sheet: second, row: 1, col: 1 },
  });

  // The Keyboard shortcuts panel finds a command by its pressed keys,
  // records new keys for Bold, and the new keys bold the active cell at once.
  // The modifier the page treats as Mod: ⌘ where it reports an Apple platform, else Ctrl.
  const mod = await page.evaluate(() => {
    const shown = window.__sheetwriteSpreadsheetGrid;
    if (!shown) throw new Error("The spreadsheet showcase has not published its grid");
    // The shell's grid has no chrome of its own; keep it that way.
    shown.setConfig({ toolbar: false, tabs: false, keyboardSettings: true });
    const events: KeyBindings[] = [];
    window.__keyBindingEvents = events;
    shown.on("key-bindings-change", ({ bindings }) => events.push(bindings));
    const apple = /Mac|iPhone|iPad|iPod/i;
    return apple.test(navigator.platform) || apple.test(navigator.userAgent) ? "Meta" : "Control";
  });
  await grid.focus();
  await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.openKeyboardSettings());
  const panel = page.getByRole("dialog", { name: "Keyboard shortcuts" });
  await expect(panel).toBeVisible();
  const search = panel.getByRole("searchbox", { name: "Search commands or press keys" });
  await expect(search).toBeFocused();
  await page.keyboard.press(`${mod}+Shift+L`);
  await expect(panel.locator("tr[data-action]:visible")).toHaveCount(1);
  await expect(panel.locator('tr[data-action="toggleFilter"]')).toBeVisible();
  await search.fill("bold");
  const bold_label = await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.getShortcutLabel("bold"),
  );
  await panel.getByRole("button", { name: `Change ${bold_label} for Bold` }).click();
  await expect(panel.getByRole("status")).toHaveText(
    "Recording keys for Bold. Press the new keys, or Escape to cancel.",
  );
  await page.keyboard.press(`${mod}+Alt+K`);
  await expect(panel.getByRole("status")).toContainText("Bold now uses");
  expect(await page.evaluate(() => window.__keyBindingEvents)).toEqual([
    { bold: ["Mod+Alt+K", "Mod+2"] },
  ]);
  // A binding's remove button and the row's Add keys stay hidden until the
  // row has the pointer or the focus; Tab from the binding reaches them, and
  // they show.
  const remove = panel.getByRole("button", { name: /^Remove .* from Bold$/ }).first();
  const add = panel.getByRole("button", { name: "Add keys for Bold" });
  const remove_width = () => remove.evaluate((element) => element.getBoundingClientRect().width);
  const add_opacity = () => add.evaluate((element) => getComputedStyle(element).opacity);
  await page.mouse.move(0, 0);
  await search.focus();
  expect([await remove_width(), await add_opacity()]).toEqual([0, "0"]);
  await panel
    .getByRole("button", { name: /^Change .* for Bold$/ })
    .first()
    .focus();
  await page.keyboard.press(tab);
  await expect(remove).toBeFocused();
  expect(await remove_width()).toBeGreaterThan(0);
  // Bold's second binding, its remove button, then Add keys.
  for (let step = 0; step < 3; step++) await page.keyboard.press(tab);
  await expect(add).toBeFocused();
  expect(await add_opacity()).toBe("1");
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await expect(grid).toBeFocused();
  await page.keyboard.press(`${mod}+Alt+K`);
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getFocusCellStyle().bold))
    .toBe(true);
});

test("a warning whose list scrolls keeps the list as a Tab stop, so the keyboard can scroll it @portability", async ({
  page,
  browserName: browser_name,
}) => {
  await open(page);
  // More lines than the list's eight show.
  const lost = 14;
  await page.evaluate((count) => {
    void window.__sheetwriteSpreadsheetGrid?.confirmXlsxExport(
      Array.from({ length: count }, (_, index) => ({
        code: "unsupported-feature" as const,
        message: `Feature ${index}`,
        lost: `Feature ${index}`,
      })),
    );
  }, lost);
  const warning = page.getByRole("alertdialog", { name: "Export XLSX" });
  const lines = warning.getByRole("list");
  await expect(lines.getByRole("listitem")).toHaveCount(lost);
  await warning.getByRole("button", { name: "Close Export XLSX" }).focus();
  const tab = tabKey(browser_name);
  await page.keyboard.press(tab);
  await expect(lines).toBeFocused();
  await page.keyboard.press(tab);
  await expect(warning.getByRole("button", { name: "Export", exact: true })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(warning).toHaveCount(0);
});

test("Format Cells keeps each tab's rows at the top: the tallest tab's height leaves its space below them @portability", async ({
  page,
}) => {
  await open(page);
  await select_range(page, 1, 1, 2, 2);
  await page.keyboard.press("Control+Digit1");
  const dialog = page.getByRole("dialog", { name: "Format Cells", exact: true });
  for (const name of ["Number", "Alignment", "Font", "Border", "Fill"]) {
    await dialog.getByRole("tab", { name, exact: true }).click();
    // Each control's place in the panel with the shared height and with the
    // tab's own height: the shared height must not spread the rows apart.
    // The dialog re-centres when the panel shrinks, so places are measured
    // from the panel's top.
    const moved = await dialog.locator("[role=tabpanel]:not([hidden])").evaluate((panel) => {
      const shown = panel as HTMLElement;
      const tops = () => {
        const top = shown.getBoundingClientRect().top;
        return [...shown.querySelectorAll("input, select, button, [role=listbox], output")]
          .filter((control) => control.getClientRects().length > 0)
          .map((control) => Math.round(control.getBoundingClientRect().top - top));
      };
      const shared = tops();
      const height = shown.style.minHeight;
      shown.style.minHeight = "0px";
      const own = tops();
      shown.style.minHeight = height;
      return shared.filter((top, at) => top !== own[at]).length;
    });
    expect(moved, `${name} tab`).toBe(0);
  }
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
});

/**
 * Open the Color palette of Format Cells' `tab` (Font or Border) and check
 * where it lies: under its button, within the dialog's sides and its body, and
 * off the tab strip. A palette taller than the body (a phone's, turned for
 * touch) is scrolled up to fill most of the body instead.
 */
async function expect_palette_in_dialog(dialog: Locator, tab: string): Promise<void> {
  await dialog.getByRole("tab", { name: tab, exact: true }).click();
  const panel = dialog.getByRole("tabpanel", { name: tab, exact: true });
  await panel.getByRole("button", { name: "Color Automatic", exact: true }).click();
  const palette = panel.locator(".sheetwrite-color-popover");
  await expect(palette).toBeVisible();
  await nextFrames(dialog.page());
  const boxes = await palette.evaluate((element) => {
    const box = (node: Element | null | undefined) => {
      if (!node) throw new Error("A part of Format Cells is missing");
      const { left, top, right, bottom } = node.getBoundingClientRect();
      return { left, top, right, bottom };
    };
    const frame = element.closest("[role=dialog]");
    return {
      palette: box(element),
      button: box(element.closest(".sheetwrite-dialog-field")?.querySelector("button")),
      body: box(element.closest(".sheetwrite-dialog-body")),
      dialog: box(frame),
      tabs: box(frame?.querySelector("[role=tablist]")),
      // A phone's palette lies in the body's flow; a wider screen's floats.
      floats: getComputedStyle(element).position !== "static",
    };
  });
  const { palette: box, button, body, dialog: frame, tabs, floats } = boxes;
  expect(box.top).toBeGreaterThanOrEqual(button.bottom - 0.5);
  expect(box.left).toBeGreaterThanOrEqual(frame.left - 0.5);
  expect(box.right).toBeLessThanOrEqual(frame.right + 0.5);
  const shown = body.bottom - body.top;
  // A floating palette keeps its box in view. A palette and its box that fit
  // the body both show; when they do not, a phone's palette shows whole and
  // lets its box scroll away, never past the palette's own top. The body
  // scrolls by whole pixels, so its end may stop under a pixel short.
  if (floats || box.bottom - button.top <= shown) {
    expect(button.top).toBeGreaterThanOrEqual(body.top - 0.5);
  }
  if (box.bottom - button.top <= shown || (!floats && box.bottom - box.top <= shown)) {
    expect(box.top).toBeGreaterThanOrEqual(body.top - 0.5);
    expect(box.bottom).toBeLessThanOrEqual(body.bottom + 1);
  } else {
    expect(box.top - body.top).toBeLessThanOrEqual(shown / 4);
  }
  const covers_tabs =
    Math.min(box.right, tabs.right) - Math.max(box.left, tabs.left) > 0.5 &&
    Math.min(box.bottom, tabs.bottom) - Math.max(box.top, tabs.top) > 0.5;
  expect(covers_tabs, `${tab} Color covers the tabs`).toBe(false);

  // Escape closes the palette, not the dialog.
  await dialog.page().keyboard.press("Escape");
  await expect(palette).toBeHidden();
  await expect(dialog).toBeVisible();
}

test("Format Cells opens the Font and Border Color palettes under their box, inside the dialog and clear of its tabs", async ({
  page,
}) => {
  await open(page, 1_440, 900);
  await select_range(page, 1, 1);
  await page.keyboard.press("Control+Digit1");
  const dialog = page.getByRole("dialog", { name: "Format Cells", exact: true });
  await expect_palette_in_dialog(dialog, "Font");
  await expect_palette_in_dialog(dialog, "Border");
});

/**
 * The middle of the cell at sheet `row`, `col` in the window, found through
 * the grid's hit test along the cells' first column and row on screen.
 */
async function cell_middle(
  page: Page,
  row: number,
  col: number,
): Promise<{ x: number; y: number }> {
  return page.evaluate(
    ([target_row, target_col]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const scroller = document.querySelector(".sheetwrite-scroller");
      if (!grid || !scroller)
        throw new Error("The spreadsheet showcase has not published its grid");
      const box = scroller.getBoundingClientRect();
      const span = (from: number, to: number, hits: (at: number) => boolean) => {
        const found: number[] = [];
        for (let at = Math.ceil(from); at < to; at++) if (hits(at)) found.push(at);
        if (found.length === 0)
          throw new Error(`No cell at row ${target_row}, column ${target_col}`);
        return (Math.min(...found) + Math.max(...found)) / 2;
      };
      const middle_x = box.left + box.width / 2;
      const y = span(
        box.top,
        box.bottom,
        (at) => grid.getCellAtPoint(middle_x, at)?.row === target_row,
      );
      const x = span(box.left, box.right, (at) => grid.getCellAtPoint(at, y)?.col === target_col);
      return { x, y };
    },
    [row, col] as const,
  );
}

/**
 * Bring the grid to the middle of the screen, tap its active cell and return
 * the touch action bar that opens (the cell menu laid out in one row).
 */
async function tap_active_cell(page: Page): Promise<Locator> {
  const scroller = page.locator(".sheetwrite-scroller").first();
  await scroller.evaluate((element) => element.scrollIntoView({ block: "center" }));
  const active = await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.getActiveSheetCell(),
  );
  if (!active) throw new Error("The grid must have an active cell");
  const target = await cell_middle(page, active.row, active.col);
  await page.touchscreen.tap(target.x, target.y);
  const bar = page.locator('.sheetwrite-context-menu[aria-orientation="horizontal"]');
  await expect(bar).toBeVisible();
  return bar;
}

/** How a test selects Date, Units and Revenue (A1:A12, E1:E12, G1:G12). */
type SalesSelection = "name box" | "Ctrl and drag" | "touch";

/**
 * Select Date, Units and Revenue and choose Insert › Chart: through the name
 * box, by dragging each column with Ctrl or Cmd held after the first, or by
 * touch on a phone, where Insert and Chart may sit behind More tabs and More
 * groups. A docked Chart panel opens on a desktop; on a phone, where a panel
 * covers the grid, the chart shows selected and no panel opens. `reference`
 * selects other ranges through the name box, and `kind` picks that chart kind
 * from the Chart menu instead of the button's column chart.
 */
async function insert_sales_chart(
  page: Page,
  how: SalesSelection = "name box",
  { reference = "A1:A12,E1:E12,G1:G12", kind }: { reference?: string; kind?: string } = {},
): Promise<void> {
  if (how === "Ctrl and drag") {
    for (const [index, col] of [0, 4, 6].entries()) {
      const start = await cell_middle(page, 0, col);
      const end = await cell_middle(page, 11, col);
      if (index > 0) await page.keyboard.down("ControlOrMeta");
      await page.mouse.move(start.x, start.y);
      await page.mouse.down();
      await page.mouse.move(end.x, end.y, { steps: 6 });
      await page.mouse.up();
      if (index > 0) await page.keyboard.up("ControlOrMeta");
    }
  } else await select(page, reference);
  const touch = how === "touch";
  const press = (locator: Locator) => (touch ? locator.tap() : locator.click());
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  const insert = ribbon.getByRole("tab", { name: "Insert", exact: true });
  if (await insert.isVisible()) await press(insert);
  else {
    await press(ribbon.getByRole("button", { name: "More tabs" }));
    await press(page.getByRole("menuitem", { name: "Insert", exact: true }));
  }
  const chart = page.getByRole("button", { name: "Chart", exact: true }).locator("visible=true");
  if ((await chart.count()) === 0) await press(ribbon.getByRole("button", { name: "More groups" }));
  if (kind === undefined) await press(chart.first());
  else {
    await press(
      page.getByRole("button", { name: "Chart options", exact: true }).locator("visible=true"),
    );
    await press(page.getByRole("menuitem", { name: kind, exact: true }));
  }
  await expect(page.locator("[data-chart-id]").first()).toHaveAttribute("data-selected");
  if (touch) await expect(page.locator(".sheetwrite-panel")).toBeHidden();
  else await expect(page.locator(".sheetwrite-panel")).toBeVisible();
}

/**
 * Expect the new chart whole inside the cells on screen and inside the
 * window, and with `panel`, clear of that docked panel by a pixel or more.
 * Excel never puts a new chart off screen. The grid measures its cells in
 * whole pixels, so allow one pixel at the cells' edges.
 */
async function expect_chart_in_cells(page: Page, panel?: { x: number }): Promise<void> {
  const chart = await settled_box(page, page.locator("[data-chart-id]").first());
  const cells = await settled_box(page, page.locator(".sheetwrite-scroller").first());
  const window_size = await page.evaluate(() => ({ width: innerWidth, height: innerHeight }));
  if (!chart || !cells) throw new Error("The chart and the cells must have boxes");
  const where = JSON.stringify({ chart, cells, window_size, panel });
  expect(chart.x, where).toBeGreaterThanOrEqual(Math.max(cells.x, 0));
  expect(chart.y, where).toBeGreaterThanOrEqual(Math.max(cells.y, 0));
  expect(chart.x + chart.width, where).toBeLessThanOrEqual(cells.x + cells.width + 1);
  expect(chart.y + chart.height, where).toBeLessThanOrEqual(cells.y + cells.height + 1);
  expect(chart.x + chart.width, where).toBeLessThanOrEqual(window_size.width);
  expect(chart.y + chart.height, where).toBeLessThanOrEqual(window_size.height);
  if (panel) expect(chart.x + chart.width, where).toBeLessThanOrEqual(panel.x - 1);
}

/** Rows into the chart where its pixels are sampled: inside its border and top margin, clear of its handles. */
const CHART_SAMPLE_INSET = 4;
/** How near the chart's middle a sample may not be: the top handle sits there. */
const CHART_HANDLE_REACH = 16;

/**
 * Expect the chart to cover the selection under it, as Excel draws charts
 * above the cells and their selection. Near the chart's top, its pixel over
 * the selected column `selected` matches its pixel over a column outside the
 * selection (A, E and G), not the selection's tint.
 */
async function expect_chart_over_selection(page: Page, selected: number): Promise<void> {
  const frame = page.locator("[data-chart-id]").first();
  const placed = await frame.boundingBox();
  const viewport = page.viewportSize();
  if (!placed || !viewport) throw new Error("The chart and the page must have boxes");
  // Bring the chart on screen, where a screenshot can sample it.
  await page.evaluate((dy) => window.scrollBy(0, dy), placed.y - viewport.height / 4);
  const chart = await settled_box(page, frame);
  if (!chart) throw new Error("The chart must have a box");
  const line = chart.y + CHART_SAMPLE_INSET;
  const spans = await page.evaluate(
    ([left, right, y]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (!grid) throw new Error("The spreadsheet showcase has not published its grid");
      const found: Record<number, [number, number]> = {};
      for (let x = Math.ceil(left); x < right; x++) {
        const col = grid.getCellAtPoint(x, y)?.col;
        if (col === undefined) continue;
        found[col] = [found[col]?.[0] ?? x, x];
      }
      return found;
    },
    [chart.x + CHART_SAMPLE_INSET, chart.x + chart.width - CHART_SAMPLE_INSET, line] as const,
  );
  const middle = chart.x + chart.width / 2;
  const sample_x = (col: string) => {
    const [from = 0, to = 0] = spans[Number(col)] ?? [];
    return Math.round((from + to) / 2);
  };
  const clear = Object.keys(spans).filter(
    (col) => Math.abs(sample_x(col) - middle) > CHART_HANDLE_REACH,
  );
  const plain = clear.find((col) => ![0, 4, 6].includes(Number(col)));
  if (!clear.includes(String(selected)) || plain === undefined) {
    throw new Error(`The chart must cross column ${selected} and one outside the selection`);
  }
  const image = await page.screenshot({
    clip: { x: chart.x, y: line, width: chart.width, height: 1 },
    scale: "css",
  });
  const pixels = await screenshotPixels(page, image);
  const pixel = (x: number) => {
    const offset = Math.round(x - chart.x) * 4;
    return Array.from(pixels.subarray(offset, offset + 3));
  };
  const under_selection = pixel(sample_x(String(selected)));
  const beside_selection = pixel(sample_x(plain));
  const where = `x ${sample_x(String(selected))} and ${sample_x(plain)} of ${chart.x}+${chart.width}, ${pixels.length / 4} pixels`;
  expect(under_selection, where).toHaveLength(3);
  expect(beside_selection, where).toHaveLength(3);
  expect(under_selection, where).toEqual(beside_selection);
}

test("Insert › Chart over Date, Units and Revenue puts the chart in view beside its docked panel", async ({
  page,
}) => {
  // Without the name box the page stays at its top, and the grid runs past the window's foot.
  await open(page, 1_440, 900);
  await insert_sales_chart(page, "Ctrl and drag");
  const docked = await settled_box(page, page.locator(".sheetwrite-panel-host").first());
  if (!docked) throw new Error("The panel must have a box");
  await expect_chart_in_cells(page, docked);

  await open(page, 1_440, 900);
  await insert_sales_chart(page);
  const panel = await settled_box(page, page.locator(".sheetwrite-panel-host").first());
  if (!panel) throw new Error("The panel must have a box");
  await expect_chart_in_cells(page, panel);
  await expect_chart_over_selection(page, 4);

  // Above the selection, the chart still takes its own clicks, and a cell
  // beside it still takes the cell's.
  const frame = page.locator("[data-chart-id]").first();
  const chart = await settled_box(page, frame);
  if (!chart) throw new Error("The chart must have a box");
  const outside = { x: chart.x - CHART_HANDLE_REACH, y: chart.y + chart.height / 2 };
  const cell = await page.evaluate(
    ({ x, y }) => window.__sheetwriteSpreadsheetGrid?.getCellAtPoint(x, y),
    outside,
  );
  await page.mouse.click(outside.x, outside.y);
  await expect(frame).not.toHaveAttribute("data-selected");
  expect(
    await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getActiveSheetCell()),
  ).toEqual(cell);
  await page.mouse.click(chart.x + chart.width / 2, chart.y + chart.height / 2);
  await expect(frame).toHaveAttribute("data-selected");
});

/**
 * The page's "Name a range" and "Chart two columns" steps: name G2:G49
 * Revenue in the name box, total it with =SUM(Revenue) in G50, then chart the
 * union A1:A49,G1:G49 as a line, where Date gives the categories and Revenue
 * is the one series.
 */
async function walk_name_and_chart_steps(page: Page, how: SalesSelection): Promise<void> {
  await select(page, "G2:G49");
  await select(page, "Revenue");
  const names = await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.store
      .getWorkbook()
      .namedRanges?.map((definition) => definition.name),
  );
  expect(names).toContain("Revenue");
  await select(page, "G50");
  await page.keyboard.type("=SUM(Revenue)");
  await page.keyboard.press("Enter");
  // SUM and the Summary's SUMIFs add the same orders in another order.
  const total = (await cell(page, "sales", 49, 6)).resolved;
  const summary = (await cell(page, "summary", 5, 2)).resolved;
  if (typeof total !== "number" || typeof summary !== "number")
    throw new Error(`G50 and the Summary total must be numbers: ${total}, ${summary}`);
  expect(total).toBeCloseTo(summary, 2);

  await insert_sales_chart(page, how, { reference: "A1:A49,G1:G49", kind: "Line" });
  const charts = await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.getCharts().map((chart) => ({
      kind: chart.kind,
      series: chart.series.map((series) => ({
        values:
          series.values !== "#REF!" && "start" in series.values ? series.values.start.col : null,
        categories:
          series.categories !== undefined &&
          series.categories !== "#REF!" &&
          "start" in series.categories
            ? series.categories.start.col
            : null,
      })),
    })),
  );
  expect(charts).toEqual([{ kind: "line", series: [{ values: 6, categories: 0 }] }]);
}

/**
 * The Theme control: Blue sets Theme.accent and the selection outline, and the
 * code shows both; Compact and Square set the density and radius tokens the
 * shell reads.
 */
async function walk_theme_control(page: Page, touch: boolean): Promise<void> {
  const press = (locator: Locator) => (touch ? locator.tap() : locator.click());
  const code = page.getByTestId("spreadsheet-theme-code");
  await press(page.getByRole("group", { name: "Accent" }).getByRole("button", { name: "Blue" }));
  await expect(code).toContainText(/accent: "#(0f6cbd|62abf5)"/);
  await expect(code).toContainText(/selectionBorder: "#(0f6cbd|62abf5)"/);
  await expect
    .poll(() => page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getTheme().selectionBorder))
    .toMatch(/^#(0f6cbd|62abf5)$/);
  await press(
    page.getByRole("group", { name: "Density" }).getByRole("button", { name: "Compact" }),
  );
  await press(page.getByRole("group", { name: "Corners" }).getByRole("button", { name: "Square" }));
  await expect(code).toContainText("--sheetwrite-unit: 3px;");
  await expect(code).toContainText("--sheetwrite-radius-scale: 0;");
  const tokens = await page
    .locator(".sheetwrite-shell")
    .first()
    .evaluate((shell) => {
      const style = getComputedStyle(shell);
      return {
        unit: style.getPropertyValue("--sheetwrite-unit").trim(),
        radius: style.getPropertyValue("--sheetwrite-radius-scale").trim(),
        accent: style.getPropertyValue("--sheetwrite-color-accent").trim(),
      };
    });
  expect(tokens.unit).toBe("3px");
  expect(tokens.radius).toBe("0");
  expect(tokens.accent).not.toBe("");
}

test("Chart Elements, Chart Design and the Format pane format the selected chart, each one undo step @portability", async ({
  page,
}) => {
  await open(page, 1_440, 900);
  await insert_sales_chart(page);
  const chart = page.locator("[data-chart-id]").first();
  const labels = chart.locator(".sheetwrite-chart-data-labels text");

  // Chart Elements (+): Data Labels shows each value over its column.
  await chart.getByRole("button", { name: "Chart Elements" }).click();
  const flyout = page.getByRole("dialog", { name: "Chart Elements" });
  await flyout.getByRole("checkbox", { name: "Data Labels" }).check();
  await expect(labels.first()).toBeVisible();
  // Data Table adds the table with legend keys, as Excel's box does, and takes it away.
  // chart-svg.test.ts checks how it draws: a chart too small for its table draws none.
  const data_table = () =>
    page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      return grid?.getCharts(grid.getActiveSheet())[0]?.dataTable ?? null;
    });
  const table = flyout.getByRole("checkbox", { name: "Data Table" });
  await table.check();
  await expect.poll(data_table).toEqual({ legendKeys: true });
  await table.uncheck();
  await expect.poll(data_table).toBeNull();
  await page.keyboard.press("Escape");
  await expect(flyout).toBeHidden();

  // Chart Design shows while the chart is selected; Change Colors repaints the columns.
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Chart Design" }).click();
  await ribbon.getByRole("button", { name: "Change Colors" }).click();
  // The gallery opens in the shell, outside the grid, and still draws each palette's colours.
  const palette = page.getByRole("menuitemradio", { name: "Monochromatic Palette 1", exact: true });
  await expect(palette.locator(".sheetwrite-chart-palette > *").first()).not.toHaveCSS(
    "background-color",
    "rgba(0, 0, 0, 0)",
  );
  await palette.click();
  await expect(chart.locator(".sheetwrite-chart-series").first()).toHaveAttribute(
    "fill",
    /color-mix/,
  );

  // More Options… opens the Format pane; the value axis takes minor gridlines.
  await chart.getByRole("button", { name: "Chart Elements" }).click();
  await flyout.getByRole("button", { name: "More Options…" }).click();
  const pane = page.locator(".sheetwrite-panel");
  await expect(pane.getByRole("heading", { name: "Format Chart Area" })).toBeVisible();
  await pane.getByRole("combobox", { name: "Element" }).click();
  await page.getByRole("option", { name: "Vertical (Value) Axis" }).click();
  await expect(pane.getByRole("heading", { name: "Format Axis" })).toBeVisible();
  await pane.getByRole("checkbox", { name: "Minor Gridlines" }).check();
  const minor = chart.locator(".sheetwrite-chart-minor-gridlines line");
  await expect(minor.first()).toBeAttached();

  // Each change is one undo step: the gridlines go, then the palette.
  await page.locator(".sw-demo-grid .sheetwrite, .sheetwrite").first().focus();
  await page.keyboard.press("ControlOrMeta+z");
  await expect(minor).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(chart.locator(".sheetwrite-chart-series").first()).not.toHaveAttribute(
    "fill",
    /color-mix/,
  );
  await expect(labels.first()).toBeVisible();
});

test("Format Axis › Categories in reverse order runs the categories from the far end", async ({
  page,
}) => {
  await open(page, 1_440, 900);
  await insert_sales_chart(page);
  const chart = page.locator("[data-chart-id]").first();
  const leftmost = () =>
    chart.locator(".sheetwrite-chart-category-axis text").first().textContent();
  const labels = await chart.locator(".sheetwrite-chart-category-axis text").allTextContents();

  await chart.getByRole("button", { name: "Chart Elements" }).click();
  await page
    .getByRole("dialog", { name: "Chart Elements" })
    .getByRole("button", { name: "More Options…" })
    .click();
  const pane = page.locator(".sheetwrite-panel");
  await pane.getByRole("combobox", { name: "Element" }).click();
  await page.getByRole("option", { name: /Horizontal \(Category\) Axis/ }).click();
  await pane.getByRole("checkbox", { name: "Categories in reverse order" }).check();
  // The first category no longer sits at the left.
  await expect.poll(leftmost).not.toBe(labels[0]);
});

test("Format Data Series smooths a line and gives it built-in markers with their own fill", async ({
  page,
}) => {
  await open(page, 1_440, 900);
  await insert_sales_chart(page, "name box", { kind: "Line" });
  const chart = page.locator("[data-chart-id]").first();
  await chart.getByRole("button", { name: "Chart Elements" }).click();
  await page
    .getByRole("dialog", { name: "Chart Elements" })
    .getByRole("button", { name: "More Options…" })
    .click();
  const pane = page.locator(".sheetwrite-panel");
  await pane.getByRole("combobox", { name: "Element" }).click();
  await page
    .getByRole("option", { name: /^Series/ })
    .first()
    .click();
  await expect(pane.getByRole("heading", { name: "Format Data Series" })).toBeVisible();

  await pane.getByRole("checkbox", { name: "Smoothed line" }).check();
  await expect(chart.locator(".sheetwrite-chart-line").first()).toHaveAttribute("d", /C/);

  await pane.getByRole("combobox", { name: "Marker", exact: true }).click();
  await page.getByRole("option", { name: "Built-in" }).click();
  await pane.getByRole("combobox", { name: "Type", exact: true }).click();
  await page.getByRole("option", { name: "Triangle" }).click();
  await expect(chart.locator(".sheetwrite-chart-markers").first()).toBeAttached();
  const fills = pane.getByRole("combobox", { name: "Fill", exact: true });
  await fills.click();
  await page.getByRole("option", { name: "No fill" }).click();
  await expect(chart.locator(".sheetwrite-chart-markers").first()).toHaveAttribute("fill", "none");
});

test("Chart Elements › Axes deletes both axes, and Gap Width spaces the columns", async ({
  page,
}) => {
  await open(page, 1_440, 900);
  await insert_sales_chart(page);
  const chart = page.locator("[data-chart-id]").first();
  await chart.getByRole("button", { name: "Chart Elements" }).click();
  const flyout = page.getByRole("dialog", { name: "Chart Elements" });
  await flyout.getByRole("checkbox", { name: "Axes", exact: true }).uncheck();
  await expect(chart.locator(".sheetwrite-chart-category-axis text")).toHaveCount(0);
  await expect(chart.locator(".sheetwrite-chart-value-axis text")).toHaveCount(0);
  await flyout.getByRole("checkbox", { name: "Axes", exact: true }).check();
  await expect(chart.locator(".sheetwrite-chart-value-axis text").first()).toBeVisible();

  await flyout.getByRole("button", { name: "More Options…" }).click();
  const pane = page.locator(".sheetwrite-panel");
  await pane.getByRole("combobox", { name: "Element" }).click();
  await page
    .getByRole("option", { name: /^Series/ })
    .first()
    .click();
  const width = () =>
    chart
      .locator(".sheetwrite-chart-bar")
      .first()
      .evaluate((bar) => Number(bar.getAttribute("width")));
  const before = await width();
  const gap = pane.getByRole("textbox", { name: "Gap Width (%)" });
  await gap.fill("0");
  await gap.press("Enter");
  await expect.poll(width).toBeGreaterThan(before);
});

test("Format Legend moves the legend to Top Right and deletes an entry", async ({ page }) => {
  await open(page, 1_440, 900);
  await insert_sales_chart(page);
  const chart = page.locator("[data-chart-id]").first();
  // The chart is selected before its SVG renderer arrives and draws it, so
  // wait for the legend: one entry per series, Units and Revenue.
  const items = chart.locator(".sheetwrite-chart-legend-item");
  await expect(items).toHaveText(["Units", "Revenue"]);

  await chart.getByRole("button", { name: "Chart Elements" }).click();
  await page
    .getByRole("dialog", { name: "Chart Elements" })
    .getByRole("button", { name: "More Options…" })
    .click();
  const pane = page.locator(".sheetwrite-panel");
  await pane.getByRole("combobox", { name: "Element" }).click();
  await page.getByRole("option", { name: "Legend", exact: true }).click();
  await expect(pane.getByRole("heading", { name: "Format Legend" })).toBeVisible();

  await pane.getByRole("combobox", { name: "Legend Position" }).click();
  await page.getByRole("option", { name: "Top Right" }).click();
  await expect(chart.locator(".sheetwrite-chart-legend")).toHaveAttribute(
    "data-placement",
    "topRight",
  );

  // The last entry's check box in Legend Entries; the Font section's check boxes follow it.
  await pane
    .locator(".sheetwrite-panel-section", {
      has: page.getByRole("heading", { name: "Legend Entries" }),
    })
    .locator(".sheetwrite-panel-check input")
    .last()
    .uncheck();
  await expect(items).toHaveText(["Units"]);
});

test("the try steps: a named range, a Date and Revenue line chart, dates through Format Cells, Row Above, and the theme control", async ({
  page,
}) => {
  await open(page, 1_440, 900);
  await walk_name_and_chart_steps(page, "name box");

  await open(page, 1_440, 900);
  await select(page, "A2:A49");
  const grid = page.getByRole("group", { name: "Spreadsheet grid" });
  await grid.press("ControlOrMeta+1");
  const dialog = page.getByRole("dialog", { name: "Format Cells", exact: true });
  await dialog.getByRole("tab", { name: "Number", exact: true }).click();
  await dialog.getByRole("option", { name: "Date", exact: true }).click();
  await dialog.getByRole("option", { name: "2-Jan-26", exact: true }).click();
  await dialog.getByRole("button", { name: "OK", exact: true }).click();
  expect(
    await page.evaluate(() =>
      window.__sheetwriteSpreadsheetGrid?.getCellText({ sheet: "sales", row: 1, col: 0 }),
    ),
  ).toBe("2-Jan-26");

  const before = await cell(page, "sales", 4, 3);
  const target = await cell_middle(page, 4, 3);
  await page.mouse.click(target.x, target.y, { button: "right" });
  await page.getByRole("menuitem", { name: "Insert", exact: true }).click();
  await page.getByRole("menuitem", { name: "Row Above", exact: true }).click();
  expect((await cell(page, "sales", 4, 3)).resolved).toBe(null);
  expect((await cell(page, "sales", 5, 3)).resolved).toBe(before.resolved);

  // Create a table: Insert › Table over the orders, then its name selects its rows.
  await open(page, 1_440, 900);
  await select(page, "A1:G49");
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Insert", exact: true }).click();
  await ribbon.getByRole("button", { name: "Table", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Create Table", exact: true })
    .getByRole("button", { name: "OK", exact: true })
    .click();
  const tables = await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.store
      .getWorkbook()
      .sheets.find((sheet) => sheet.id === "sales")
      ?.tables?.map((table) => table.name),
  );
  expect(tables).toEqual(["Table1"]);
  await select(page, "Table1");
  const selected = await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getSelection());
  expect(selected?.kind === "range" && [selected.range.start.row, selected.range.end.row]).toEqual([
    1, 48,
  ]);

  await walk_theme_control(page, false);
});

test.describe("on a phone", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } });

  test("the try steps by touch: a named range, the union in the name box charted as a line, and the theme control", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await walk_name_and_chart_steps(page, "touch");
    await walk_theme_control(page, true);
  });

  test("Insert › Chart shows the new chart selected, in the cells on screen and under no panel, and touch reaches its menu and panel without a long press", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await insert_sales_chart(page, "touch");
    await expect_chart_in_cells(page);
    // Its middle and the points inside its corners hit the chart, not a panel over it.
    const chart = await settled_box(page, page.locator("[data-chart-id]").first());
    if (!chart) throw new Error("The chart must have a box");
    const left = chart.x + CHART_SAMPLE_INSET;
    const top = chart.y + CHART_SAMPLE_INSET;
    const right = chart.x + chart.width - CHART_SAMPLE_INSET;
    const bottom = chart.y + chart.height - CHART_SAMPLE_INSET;
    const points = [
      { x: chart.x + chart.width / 2, y: chart.y + chart.height / 2 },
      { x: left, y: top },
      { x: right, y: top },
      { x: left, y: bottom },
      { x: right, y: bottom },
    ];
    const hits = await page.evaluate(
      (at) =>
        at.map(({ x, y }) => Boolean(document.elementFromPoint(x, y)?.closest("[data-chart-id]"))),
      points,
    );
    expect(hits, JSON.stringify({ chart, points })).toEqual(points.map(() => true));
    await expect_chart_over_selection(page, 0);

    // iOS opens no menu on a long press. A tap on the selected chart opens
    // its menu, and the Edit chart button on its frame opens its panel.
    const frame = page.locator("[data-chart-id]").first();
    await frame.tap();
    const menu = page.locator(".sheetwrite-context-menu");
    await expect(menu.getByText("Delete chart")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await frame.getByRole("button", { name: "Edit chart" }).tap();
    await expect(page.locator(".sheetwrite-panel")).toBeVisible();
  });

  test("a tap on the active cell opens Excel mobile's action bar by the selection: one row of commands, Fill, and More for the rest", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const source = await cell(page, "sales", 4, 2);
    await select(page, "C5:C7");
    const bar = await tap_active_cell(page);

    // One row of 44 px commands inside the screen, clear of C5:C7, with no
    // keyboard shortcuts, and More last.
    const boxes = await bar
      .getByRole("menuitem")
      .evaluateAll((rows) => rows.map((row) => row.getBoundingClientRect().toJSON() as DOMRect));
    const where = JSON.stringify(boxes);
    for (const box of boxes) {
      expect(box.top, where).toBe(boxes[0]?.top);
      expect(box.height, where).toBeGreaterThanOrEqual(44);
      expect(box.width, where).toBeGreaterThanOrEqual(44);
    }
    await expect(bar.getByRole("menuitem").last()).toHaveText("More");
    expect(await bar.innerText()).not.toContain("Ctrl");
    const placed = await bar.boundingBox();
    if (!placed) throw new Error("The action bar must have a box");
    expect(placed.x).toBeGreaterThanOrEqual(0);
    expect(placed.x + placed.width).toBeLessThanOrEqual(390);
    for (const row of [4, 5, 6]) {
      const middle = await cell_middle(page, row, 2);
      const is_covered = middle.y >= placed.y && middle.y <= placed.y + placed.height;
      expect(is_covered, JSON.stringify({ placed, middle })).toBe(false);
    }

    // Fill › Down copies C5 down the selection, as Ctrl+D does.
    await bar.getByRole("menuitem", { name: "Fill" }).tap();
    await page.getByRole("menuitem", { name: "Down" }).tap();
    await expect.poll(() => cell(page, "sales", 6, 2)).toEqual(source);
    expect(await cell(page, "sales", 5, 2)).toEqual(source);

    // More lists the rest of the cell menu, still without shortcuts.
    const again = await tap_active_cell(page);
    await again.getByRole("menuitem", { name: "More" }).tap();
    const rest = page.locator(".sheetwrite-context-menu-sub");
    await expect(rest.getByRole("menuitem", { name: "Format Cells…" })).toBeVisible();
    expect(await rest.innerText()).not.toContain("Ctrl");
  });

  test("the name box goes to a column far past the grid's width and shows it", async ({ page }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const name_box = page.getByRole("combobox", { name: "Cell reference" });
    await select(page, "ZZ9");
    await expect(name_box).not.toHaveAttribute("aria-invalid", "true");
    await expect(name_box).toHaveValue("ZZ9");
    await expect(page.getByRole("group", { name: "Spreadsheet grid" })).toBeFocused();
    expect(
      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.getActiveSheetCell()),
    ).toEqual({ sheet: "sales", row: 8, col: 701 });
    // Scrolled to it: the column header shows ZZ.
    await expect(page.locator('[role="columnheader"]', { hasText: /^ZZ$/ })).toHaveCount(1);
  });

  // Excel's phone apps fill from a grip on the selection's corner. A finger
  // that drags it fills, instead of panning the sheet.
  test("a finger drags the fill handle to fill down, and the sheet does not pan", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await page.locator(".sheetwrite-scroller").first().scrollIntoViewIfNeeded();
    await select_range(page, 1, 1);
    const handle = await settled_box(page, page.locator(".sheetwrite-fill-handle").first());
    if (!handle) throw new Error("The selection must show a fill handle");
    const scroll_top = () =>
      page
        .locator(".sheetwrite-scroller")
        .first()
        .evaluate((scroller) => scroller.scrollTop);
    const before = await scroll_top();

    // Off the drawn grip's middle by more than a mouse may be, as a finger lands.
    const finger_offset = 8;
    const x = Math.round(handle.x + handle.width / 2 + finger_offset);
    const start_y = Math.round(handle.y + handle.height / 2 + finger_offset);
    // About three rows down.
    const drag_px = 100;
    const end_y = start_y + drag_px;
    const touch_steps = 8;
    const session = await page.context().newCDPSession(page);
    await session.send("Input.dispatchTouchEvent", {
      type: "touchStart",
      touchPoints: [{ x, y: start_y, id: 1 }],
    });
    for (let step = 1; step <= touch_steps; step += 1) {
      await session.send("Input.dispatchTouchEvent", {
        type: "touchMove",
        touchPoints: [
          { x, y: Math.round(start_y + ((end_y - start_y) * step) / touch_steps), id: 1 },
        ],
      });
    }
    await expect(page.locator(".sheetwrite-fill-tip")).toBeVisible();
    await session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });

    // The filled cells stay selected, B2 and the cells below it, each with B2's value.
    const filled = await page.evaluate(() => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      const selection = grid?.getSelection();
      if (!grid || selection?.kind !== "range") return null;
      const { start, end } = selection.range;
      const values: unknown[] = [];
      for (let row = start.row; row <= end.row; row++) {
        values.push(grid.store.getCell({ sheet: grid.getActiveSheet(), row, col: 1 }).resolved);
      }
      return { start, end: end.col, values };
    });
    expect(filled?.start).toEqual({ row: 1, col: 1 });
    expect(filled?.end).toBe(1);
    expect(filled?.values.length).toBeGreaterThan(1);
    expect(new Set(filled?.values).size).toBe(1);
    expect(await scroll_top()).toBe(before);
  });

  test("Format Cells ends a short tab at its last row, and the Border tab is one column: Line, Presets, then the preview", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    const grid = page.getByRole("group", { name: "Spreadsheet grid" });
    await grid.focus();
    await grid.press("ControlOrMeta+1");
    const dialog = page.getByRole("dialog", { name: "Format Cells", exact: true });
    const shown_panel = dialog.locator("[role=tabpanel]:not([hidden])");

    // The dialog fills the screen and scrolls, so no tab takes the tallest one's height.
    await dialog.getByRole("tab", { name: "Alignment", exact: true }).click();
    const space_below = await shown_panel.evaluate((panel) => {
      const last = panel.lastElementChild;
      if (!last) throw new Error("The Alignment tab is empty");
      return panel.getBoundingClientRect().bottom - last.getBoundingClientRect().bottom;
    });
    expect(space_below).toBeLessThan(1);

    await dialog.getByRole("tab", { name: "Border", exact: true }).click();
    const layout = await dialog.evaluate((element) => {
      const group_box = (name: string) => {
        const legend = [...element.querySelectorAll("legend")].find(
          (candidate) => candidate.textContent === name,
        );
        const box = legend?.parentElement?.getBoundingClientRect();
        if (!box) throw new Error(`The Border tab has no ${name} group`);
        return box;
      };
      const presets = group_box("Presets");
      const border = group_box("Border");
      const line = group_box("Line");
      const body = element.querySelector(".sheetwrite-dialog-body")?.getBoundingClientRect();
      const preview = element.querySelector('[role="img"][aria-label^="Preview"]');
      const preview_box = preview?.getBoundingClientRect();
      if (!body || !preview_box) throw new Error("The Border tab has no preview");
      return {
        lineOverPresets: line.bottom <= presets.top,
        presetsOverBorder: presets.bottom <= border.top,
        previewFits: preview_box.left >= body.left && preview_box.right <= body.right,
      };
    });
    expect(layout).toEqual({ lineOverPresets: true, presetsOverBorder: true, previewFits: true });
    // Each border button scrolls into view clear of the OK and Cancel row.
    for (const name of ["Top border", "Bottom border", "Left border", "Right border"]) {
      const button = dialog.getByRole("button", { name, exact: true });
      await button.scrollIntoViewIfNeeded();
      await button.tap({ trial: true, timeout: 5_000 });
    }
    // The Color palettes, turned for touch, lie in the dialog's scroll area
    // under their box, never over its header or tabs.
    await expect_palette_in_dialog(dialog, "Border");
    await expect_palette_in_dialog(dialog, "Font");
  });
});

test.describe("on a tablet", () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 820, height: 1180 } });

  test("the action bar has room for every command, the note command too, which a phone moves into More", async ({
    page,
  }) => {
    await page.goto("/showcases/spreadsheet/");
    await spreadsheetShowcaseReady(page);
    await select(page, "C5");
    const bar = await tap_active_cell(page);
    await expect(bar.getByRole("menuitem", { name: "Delete" })).toBeVisible();
    await expect(bar.getByRole("menuitem", { name: "New Note" })).toBeVisible();
    expect(await bar.innerText()).not.toContain("Ctrl");
  });
});
