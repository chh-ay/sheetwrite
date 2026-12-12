import type { Browser, Locator, Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, siteUrl, test } from "./fixtures.js";

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
    __sheetwriteAnalysisGrid?: Grid;
  }
}

// Screenshot assertions for the chrome on the spreadsheet showcase: each
// surface at 1440 in both themes and at 390, the phone layout.

/** The widget font of the spreadsheet showcase (docs/src/styles/tokens.css). */
const SHOWCASE_FONT = '13px "Instrument Sans Variable"';
const BOOT_TIMEOUT_MS = 40_000;
/**
 * The share of pixels a screenshot may differ by: antialiasing at glyph and
 * curve edges, never a changed size, colour or state.
 */
const MAX_DIFF_PIXEL_RATIO = 0.002;

const LOOKS = [
  { width: 1_440, height: 900, theme: "light" },
  { width: 1_440, height: 900, theme: "dark" },
  { width: 390, height: 844, theme: "light" },
] as const;

type Look = (typeof LOOKS)[number];

/**
 * The spreadsheet showcase in one width and theme, its webfont in the
 * cache: the site loads it with `font-display: optional`, so the page is
 * opened twice and the second load draws with it from the start.
 */
async function open_showcase(
  browser: Browser,
  look: Look,
  showcase: "spreadsheet" | "analysis" = "spreadsheet",
): Promise<Page> {
  const touch = look.width < 600;
  const context = await browser.newContext({
    baseURL: siteUrl(),
    viewport: { width: look.width, height: look.height },
    colorScheme: look.theme,
    hasTouch: touch,
    isMobile: touch,
  });
  await context.addInitScript(
    (theme) => localStorage.setItem("sheetwrite-theme", theme),
    look.theme,
  );
  const page = await context.newPage();
  for (let load = 0; load < 2; load++) {
    await page.goto(`/showcases/${showcase}/`);
    await page.evaluate((font) => document.fonts.load(font), SHOWCASE_FONT);
  }
  await expect
    .poll(
      () =>
        page.evaluate((name) => {
          const grid =
            name === "analysis"
              ? window.__sheetwriteAnalysisGrid
              : window.__sheetwriteSpreadsheetGrid;
          return grid !== undefined;
        }, showcase),
      { timeout: BOOT_TIMEOUT_MS },
    )
    .toBe(true);
  return page;
}

async function name_box(page: Page, reference: string): Promise<void> {
  const box = page.getByRole("textbox", { name: "Cell reference" }).first();
  await box.fill(reference);
  await box.press("Enter");
}

/** Opens the Conditional Formatting menu, through More groups on a narrow ribbon. */
async function open_cf_menu(page: Page): Promise<void> {
  const ribbon = page.getByRole("region", { name: "Ribbon" }).first();
  const command = page
    .getByRole("button", { name: "Conditional Formatting", exact: true })
    .locator("visible=true");
  if ((await command.count()) === 0) {
    const more = ribbon.getByRole("button", { name: "More groups" });
    if (await more.isVisible()) await more.click();
    else await ribbon.getByRole("button", { name: "Styles", exact: true }).click();
  }
  await command.first().click();
  await expect(page.locator("[role=menu]").locator("visible=true").first()).toBeVisible();
}

async function menu_item(page: Page, name: string | RegExp): Promise<void> {
  await page
    .locator("[role=menuitem]")
    .filter({ hasText: name })
    .locator("visible=true")
    .first()
    .click();
}

/** Two rules on the sales data: data bars over Units and a colour scale over Unit price. */
async function seed_rules(page: Page): Promise<void> {
  await name_box(page, "E2:E40");
  await open_cf_menu(page);
  await menu_item(page, "Data Bars");
  await page.getByRole("menuitem", { name: /Blue/ }).locator("visible=true").first().click();
  await name_box(page, "F2:F40");
  await open_cf_menu(page);
  await menu_item(page, "Color Scales");
  await page
    .getByRole("menuitem", { name: /Green - Yellow - Red/ })
    .locator("visible=true")
    .first()
    .click();
  await name_box(page, "C2:G40");
}

async function shoot(page: Page, dialog: Locator, name: string): Promise<void> {
  await expect(dialog).toBeVisible();
  await page.mouse.move(0, 0);
  // A row that expands, or a field whose edge eases to its hover-less
  // colour, is shot once its transitions have ended.
  await expect
    .poll(() => dialog.evaluate((root) => root.getAnimations({ subtree: true }).length))
    .toBe(0);
  await nextFrames(page);
  await expect(dialog).toHaveScreenshot(name, {
    animations: "disabled",
    caret: "hide",
    maxDiffPixelRatio: MAX_DIFF_PIXEL_RATIO,
  });
}

/** More rules than the Rules Manager's list shows without scrolling. */
const MANY_RULES = 12;

// The baselines are rendered on Linux, as CI renders them. Each dialog is
// shot at 1440 in both themes and as the phone sheet at 390.
test.describe("dialogs look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const look of LOOKS) {
    const tag = `${look.width}-${look.theme}`;

    test(`Rules Manager and New Formatting Rule, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await seed_rules(page);
      await open_cf_menu(page);
      await menu_item(page, "Manage Rules…");
      const manager = page.getByRole("dialog", { name: "Conditional Formatting Rules Manager" });
      await shoot(page, manager, `rules-manager-${tag}.png`);
      // The selected rule takes the tint; on a phone its row expands to the
      // Applies to field. The press is on the row's first line, so the field
      // that opens never starts under the pointer in its hover state.
      await manager
        .getByRole("row")
        .nth(1)
        .click({ position: { x: 4, y: 4 } });
      await expect(manager.getByRole("row").nth(1)).toHaveAttribute("aria-selected", "true");
      await shoot(page, manager, `rules-manager-selected-${tag}.png`);
      await manager.getByRole("button", { name: "New Rule…" }).click();
      await shoot(page, page.getByRole("dialog").nth(1), `new-rule-${tag}.png`);
      await page.context().close();
    });

    // More rules than the list shows: it scrolls, and every rule keeps its
    // row; on a phone the selected one still opens its Applies to field.
    test(`Rules Manager with more rules than fit, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await page.evaluate((count) => {
        const grid = window.__sheetwriteSpreadsheetGrid;
        if (!grid) throw new Error("the spreadsheet grid is unavailable");
        const sheet = grid.getActiveSheet();
        const range = { sheet, start: { row: 1, col: 4 }, end: { row: 39, col: 5 } };
        grid.setConditionalFormats(
          Array.from({ length: count }, (_rule, index) => ({
            range,
            when: { kind: "greaterThan" as const, value: index },
            style: { bold: true },
          })),
        );
        grid.setSelection({ kind: "range", range });
      }, MANY_RULES);
      await open_cf_menu(page);
      await menu_item(page, "Manage Rules…");
      const manager = page.getByRole("dialog", { name: "Conditional Formatting Rules Manager" });
      await manager
        .getByRole("row")
        .nth(2)
        .click({ position: { x: 4, y: 4 } });
      await expect(manager.getByRole("row").nth(2)).toHaveAttribute("aria-selected", "true");
      await shoot(page, manager, `rules-manager-many-${tag}.png`);
      await page.context().close();
    });

    test(`Format Cells and Sort, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await name_box(page, "B3");
      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.formatCells());
      const format_cells = page.getByRole("dialog", { name: "Format Cells" });
      await format_cells.getByRole("tab", { name: "Font" }).click();
      await shoot(page, format_cells, `format-cells-font-${tag}.png`);
      // The strip keeps each label on one line and scrolls the shown tab into view.
      await format_cells.getByRole("tab", { name: "Alignment" }).click();
      await shoot(page, format_cells, `format-cells-alignment-${tag}.png`);
      await page.keyboard.press("Escape");
      await expect(format_cells).toHaveCount(0);

      await name_box(page, "A1:H40");
      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.customSort());
      await shoot(page, page.getByRole("dialog", { name: "Sort" }), `sort-${tag}.png`);
      await page.context().close();
    });
  }
});

// The ribbon's Home tab, the Conditional Formatting menu, the cell's context
// menu and a dropdown list.
test.describe("menus and ribbon look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const look of LOOKS) {
    const tag = `${look.width}-${look.theme}`;

    test(`ribbon, menus and a dropdown, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      const ribbon = page.getByRole("region", { name: "Ribbon" }).first();
      await shoot(page, ribbon, `ribbon-home-${tag}.png`);

      await open_cf_menu(page);
      const menu = page.locator("[role=menu]").locator("visible=true").first();
      await shoot(page, menu, `cf-menu-${tag}.png`);
      // A press outside closes the menu, as in Excel.
      await name_box(page, "B3");
      await expect(menu).toHaveCount(0);

      const canvas = page.locator(".sheetwrite canvas").first();
      const box = await canvas.boundingBox();
      if (box === null) throw new Error("the grid canvas has no box");
      await page.mouse.click(box.x + box.width * 0.3, box.y + box.height * 0.3, {
        button: "right",
      });
      const context_menu = page.locator(".sheetwrite-context-menu").locator("visible=true").first();
      await shoot(page, context_menu, `context-menu-${tag}.png`);
      await page.keyboard.press("Escape");
      await expect(context_menu).toHaveCount(0);

      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.formatCells());
      const format_cells = page.getByRole("dialog", { name: "Format Cells" });
      await format_cells.getByRole("tab", { name: "Alignment" }).click();
      await format_cells.locator(".sheetwrite-select").locator("visible=true").first().click();
      const dropdown = page.locator(".sheetwrite-dropdown").locator("visible=true").first();
      await shoot(page, dropdown, `dropdown-${tag}.png`);
      await page.context().close();
    });
  }
});

/**
 * Runs a ribbon command; on a phone the ribbon folds tabs into More tabs and
 * each group into one button.
 */
async function ribbon_command(
  page: Page,
  { tab, group, command }: { tab: string; group: string; command: string },
): Promise<void> {
  const tab_button = page.getByRole("tab", { name: tab, exact: true });
  if (await tab_button.isVisible()) await tab_button.click();
  else {
    await page.getByRole("button", { name: "More tabs" }).click();
    await page.getByText(tab, { exact: true }).last().click();
  }
  const shown = page.getByRole("button", { name: command, exact: true }).locator("visible=true");
  if ((await shown.count()) === 0) {
    const group_button = page
      .getByRole("group", { name: group })
      .getByRole("button", { name: group });
    if (await group_button.isVisible()) await group_button.click();
    else await page.getByRole("button", { name: "More groups" }).click();
  }
  await shown.first().click();
}

// The panels and dialogs whose lists take the list anatomy: framed rows of a
// lead, a name over secondary text and end controls; on a phone the compact
// two-line rows, the selected one expanded to its form.
test.describe("panels look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const look of LOOKS) {
    const tag = `${look.width}-${look.theme}`;

    test(`Name Manager and the data model, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await page.evaluate(() =>
        window.__sheetwriteSpreadsheetGrid?.applyTransaction({
          patches: [
            { op: "setNamedRange", namedRange: { name: "Revenue", formula: "=Sales!$G$2:$G$40" } },
            { op: "setNamedRange", namedRange: { name: "TaxRate", formula: "=0.08" } },
          ],
        }),
      );
      const panel = page.locator(".sheetwrite-panel").locator("visible=true").first();
      await ribbon_command(page, {
        tab: "Formulas",
        group: "Defined Names",
        command: "Name Manager",
      });
      await shoot(page, panel, `name-manager-${tag}.png`);
      await panel.getByRole("button", { name: "Edit TaxRate (Workbook)" }).click();
      await expect(panel.getByRole("textbox", { name: "Name", exact: true })).toHaveValue(
        "TaxRate",
      );
      await shoot(page, panel, `name-manager-selected-${tag}.png`);
      // On a phone the panel is a sheet over the ribbon.
      await panel.getByRole("button", { name: /^Close/ }).click();

      await ribbon_command(page, { tab: "Data", group: "Data Tools", command: "Data Model" });
      await expect(page.locator(".sheetwrite-panel-title")).toHaveText("Data Model");
      await shoot(page, panel, `data-model-${tag}.png`);
      await page.context().close();
    });

    test(`Find All, Custom Lists and shortcuts, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look);
      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.find());
      const find = page.locator(".sheetwrite-find").locator("visible=true").first();
      await find.locator(".sheetwrite-find-input").fill("e");
      await find.getByRole("button", { name: "Find All" }).click();
      await expect(find.locator(".sheetwrite-find-result").first()).toBeVisible();
      await shoot(page, find, `find-all-${tag}.png`);
      await page.keyboard.press("Escape");

      await name_box(page, "A1:H40");
      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.actions.customSort());
      const sort = page.getByRole("dialog", { name: "Sort" });
      await sort.getByRole("combobox", { name: /Order/ }).first().click();
      await page
        .getByRole("option", { name: /Custom List/ })
        .first()
        .click();
      await shoot(
        page,
        page.getByRole("dialog", { name: "Custom Lists" }),
        `custom-lists-${tag}.png`,
      );
      await page.keyboard.press("Escape");
      await page.keyboard.press("Escape");

      await page.evaluate(() => window.__sheetwriteSpreadsheetGrid?.openKeyboardSettings());
      await shoot(
        page,
        page.getByRole("dialog", { name: /Keyboard shortcuts/ }),
        `shortcuts-${tag}.png`,
      );
      await page.context().close();
    });

    test(`PivotTable Fields, ${tag}`, async ({ browser }) => {
      const page = await open_showcase(browser, look, "analysis");
      await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
      await page.evaluate(() => {
        const grid = window.__sheetwriteAnalysisGrid;
        grid?.setSelection({ kind: "cell", addr: { sheet: "summary", row: 2, col: 1 } });
        grid?.actions.showPivotFields();
      });
      const panel = page.locator(".sheetwrite-panel").locator("visible=true").first();
      await expect(panel.locator(".sheetwrite-panel-field-item").first()).toBeVisible();
      await shoot(page, panel, `pivot-fields-${tag}.png`);
      await page.context().close();
    });
  }
});

/** A docs page with a live grid, its webfont cached as open_showcase does. */
async function open_docs_page(browser: Browser, look: Look, path: string): Promise<Page> {
  const touch = look.width < 600;
  const context = await browser.newContext({
    baseURL: siteUrl(),
    viewport: { width: look.width, height: look.height },
    colorScheme: look.theme,
    hasTouch: touch,
    isMobile: touch,
  });
  await context.addInitScript(
    (theme) => localStorage.setItem("sheetwrite-theme", theme),
    look.theme,
  );
  const page = await context.newPage();
  for (let load = 0; load < 2; load++) {
    await page.goto(path);
    await page.evaluate((font) => document.fonts.load(font), SHOWCASE_FONT);
  }
  await expect(page.locator(".sheetwrite canvas").first()).toBeVisible({
    timeout: BOOT_TIMEOUT_MS,
  });
  return page;
}

// The docs workbenches set only the theme inputs, so their chrome is the
// UI system's in the docs palette: the shell's toolbar, fields and tabs.
test.describe("docs workbenches look", () => {
  test.skip(process.platform !== "linux", "screenshot baselines are rendered on Linux");

  for (const look of LOOKS) {
    const tag = `${look.width}-${look.theme}`;

    test(`vanilla and interoperability workbenches, ${tag}`, async ({ browser }) => {
      const page = await open_docs_page(browser, look, "/vanilla/");
      await shoot(
        page,
        page.locator(".sw-vw .sheetwrite-shell").first(),
        `vanilla-shell-${tag}.png`,
      );
      await page.goto("/showcases/interoperability/");
      await expect(page.locator(".sw-si-workbench .sheetwrite canvas").first()).toBeVisible({
        timeout: BOOT_TIMEOUT_MS,
      });
      const shell = page.locator(".sw-si-workbench .sheetwrite-shell").first();
      await shoot(page, shell, `interoperability-shell-${tag}.png`);
      await page.context().close();
    });

    // The page controls beside a workbench's grid are the product's own:
    // the vanilla scenario switcher is the segmented control, Autosave the switch.
    test(`workbench segmented control and switch, ${tag}`, async ({ browser }) => {
      const page = await open_docs_page(browser, look, "/vanilla/");
      await shoot(
        page,
        page.getByRole("tablist", { name: "Vanilla Grid scenarios" }),
        `vanilla-scenarios-${tag}.png`,
      );
      await page.goto("/showcases/database/");
      const autosave = page.getByRole("switch", { name: "Autosave" });
      await expect(autosave).toBeEnabled({ timeout: BOOT_TIMEOUT_MS });
      await shoot(page, page.locator("label", { has: autosave }), `database-autosave-${tag}.png`);
      await page.context().close();
    });

    // The buttons, chips and selects beside a grid are the product's own too:
    // the hub's filter chips and the React workbench's query controls, whose
    // two selects share a phone's row.
    test(`workbench buttons, chips and selects, ${tag}`, async ({ browser }) => {
      const page = await open_docs_page(browser, look, "/showcases/");
      await shoot(
        page,
        page.getByRole("group", { name: "Filter product examples" }),
        `hub-filters-${tag}.png`,
      );
      await page.goto("/react/");
      const controls = page.getByRole("toolbar", { name: "Query controls" });
      await expect(controls.getByRole("combobox").first()).toBeEnabled({
        timeout: BOOT_TIMEOUT_MS,
      });
      await shoot(page, controls, `react-query-controls-${tag}.png`);
      await page.context().close();
    });
  }
});
