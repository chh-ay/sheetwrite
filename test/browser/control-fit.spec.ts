import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, test } from "./fixtures.js";

// Every control of a dialog or side panel stays inside its parent's box, at a
// phone's width with a touch screen's larger targets and at a desktop's width.
// A parent sized for the fine pointer's target lets a coarse-pointer control
// spill out of it, as the Sort dialog's selected level once did. A panel's
// section heading starts where what it heads starts.

declare global {
  interface Window {
    __sheetwriteSpreadsheetGrid?: Grid;
    __sheetwriteAnalysisGrid?: Grid;
  }
}

const PHONE = { width: 390, height: 844 };
const DESKTOP = { width: 1_440, height: 900 };
/** Sub-pixel rounding a box may differ by without leaving its parent. */
const SLACK_PX = 0.5;
const CONTROLS = "button, input, textarea, select, [role=combobox], [role=tab], [role=listbox]";
const OPEN_DIALOG = "dialog[open]";
const OPEN_PANEL = ".sheetwrite-panel-host:not([hidden])";
const BOOT_TIMEOUT_MS = 30_000;
/** More rules than the Rules Manager's list shows without scrolling. */
const MANY_RULES = 12;
/** Two showcases and nine surfaces, each opened in turn. */
const AUDIT_TIMEOUT_MS = 120_000;

/**
 * The controls under `surface` whose box leaves their parent's, and the
 * buttons and tabs whose label runs out of their own box over a neighbour.
 * A scroll container's child may extend past it, and an inline or
 * `display: contents` parent has no box of its own, so neither counts.
 */
async function overflowing_controls(page: Page, surface: string): Promise<string[]> {
  return page.evaluate(
    ({ selector, controls, slack }) => {
      const root = document.querySelector(selector);
      if (root === null) return [`nothing matches ${selector}`];
      const name = (element: Element): string => {
        const label =
          element.getAttribute("aria-label") ?? element.textContent?.trim().slice(0, 24) ?? "";
        return `${element.tagName.toLowerCase()}.${[...element.classList].join(".")} "${label}"`;
      };
      const found: string[] = [];
      for (const control of root.querySelectorAll(controls)) {
        const box = control.getBoundingClientRect();
        const parent = control.parentElement;
        if (parent === null || box.width === 0 || box.height === 0) continue;
        if (control.matches("button, [role=tab]")) {
          const label = document.createRange();
          label.selectNodeContents(control);
          const text = label.getBoundingClientRect();
          if (text.width > 0 && (text.left < box.left - slack || text.right > box.right + slack)) {
            found.push(
              `${name(control)} label (${Math.round(text.left)}–${Math.round(text.right)}) leaves its box (${Math.round(box.left)}–${Math.round(box.right)})`,
            );
          }
        }
        const style = getComputedStyle(parent);
        if (style.display === "inline" || style.display === "contents") continue;
        if (/auto|scroll/.test(`${style.overflowX} ${style.overflowY}`)) continue;
        const outer = parent.getBoundingClientRect();
        const outside =
          box.left < outer.left - slack ||
          box.top < outer.top - slack ||
          box.right > outer.right + slack ||
          box.bottom > outer.bottom + slack;
        if (outside) {
          found.push(
            `${name(control)} (${Math.round(box.top)}–${Math.round(box.bottom)}) leaves ${name(parent)} (${Math.round(outer.top)}–${Math.round(outer.bottom)})`,
          );
        }
      }
      return found;
    },
    { selector: surface, controls: CONTROLS, slack: SLACK_PX },
  );
}

/** Check the open dialog with each of its tabs shown, then close it. */
async function check_dialog(page: Page, title: string, problems: string[]): Promise<void> {
  const dialog = page.getByRole("dialog", { name: title });
  await expect(dialog).toBeVisible();
  const tabs = dialog.getByRole("tab");
  const tab_count = await tabs.count();
  for (let index = 0; index < Math.max(tab_count, 1); index++) {
    if (tab_count > 0) await tabs.nth(index).click();
    for (const problem of await overflowing_controls(page, OPEN_DIALOG)) {
      problems.push(`${title}: ${problem}`);
    }
  }
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
}

/**
 * Run a ribbon command. On a phone the ribbon folds tabs into More tabs, each
 * group into one button, and the groups that still do not fit into More
 * groups, which shows their commands.
 */
async function ribbon_command(
  page: Page,
  { tab, group, command }: { tab: string; group: string; command: string },
): Promise<void> {
  const tab_button = page.getByRole("tab", { name: tab, exact: true });
  if (await tab_button.isVisible()) {
    await tab_button.click();
  } else {
    await page.getByRole("button", { name: "More tabs" }).click();
    await page.getByText(tab, { exact: true }).last().click();
  }
  const command_button = page.getByRole("button", { name: command, exact: true }).first();
  if (!(await command_button.isVisible())) {
    const folded = page.getByRole("group", { name: group }).getByRole("button", { name: group });
    const more = page.getByRole("button", { name: "More groups" });
    await ((await folded.isVisible()) ? folded : more).click();
  }
  await page.getByRole("button", { name: command, exact: true }).last().click();
}

async function spreadsheet_problems(page: Page): Promise<string[]> {
  await page.goto("/showcases/spreadsheet/");
  await expect
    .poll(() => page.evaluate(() => Boolean(window.__sheetwriteSpreadsheetGrid)), {
      timeout: BOOT_TIMEOUT_MS,
    })
    .toBe(true);
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("the spreadsheet grid is unavailable");
    grid.setSelection({ kind: "cell", addr: { sheet: grid.getActiveSheet(), row: 1, col: 0 } });
  });
  const run = (action: "customSort" | "formatCells" | "dataValidation" | "createTable") =>
    page.evaluate((name) => window.__sheetwriteSpreadsheetGrid?.actions[name](), action);
  const problems: string[] = [];

  await run("customSort");
  const sort = page.getByRole("dialog", { name: "Sort" });
  for (const label of ["Add Level", "Add Level", "Options…"]) {
    await sort.getByRole("button", { name: label }).click();
  }
  await check_dialog(page, "Sort", problems);
  await run("formatCells");
  await check_dialog(page, "Format Cells", problems);
  await run("dataValidation");
  await check_dialog(page, "Data Validation", problems);
  await run("createTable");
  await check_dialog(page, "Create Table", problems);

  // More rules than the Rules Manager's list shows at once: the list scrolls,
  // and each rule's field stays inside its row.
  await page.evaluate((count) => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("the spreadsheet grid is unavailable");
    const sheet = grid.getActiveSheet();
    const range = { sheet, start: { row: 1, col: 1 }, end: { row: 40, col: 4 } };
    grid.setConditionalFormats(
      Array.from({ length: count }, (_rule, index) => ({
        range,
        when: { kind: "greaterThan" as const, value: index },
        style: { font: { bold: true } },
      })),
    );
    grid.setSelection({ kind: "range", range });
  }, MANY_RULES);
  const ribbon = page.getByRole("region", { name: "Ribbon" }).first();
  const formatting = page
    .getByRole("button", { name: "Conditional Formatting", exact: true })
    .locator("visible=true");
  // A narrower ribbon collapses the Styles group into one button; a narrow one
  // folds it into More groups.
  const styles = ribbon
    .locator('.sheetwrite-ribbon-group[aria-label="Styles"] .sheetwrite-ribbon-group-button')
    .locator("visible=true");
  if ((await formatting.count()) === 0) {
    await (
      (await styles.count()) > 0
        ? styles.first()
        : ribbon.getByRole("button", { name: "More groups" })
    ).click();
  }
  await formatting.first().click();
  await page.getByRole("menuitem", { name: "Manage Rules…" }).click();
  const manager = page.getByRole("dialog", { name: "Conditional Formatting Rules Manager" });
  await expect(manager.getByRole("row")).toHaveCount(MANY_RULES + 1);
  const squeezed = await manager
    .getByRole("row")
    .evaluateAll(
      (rows, slack) => rows.filter((row) => row.scrollHeight > row.clientHeight + slack).length,
      SLACK_PX,
    );
  if (squeezed > 0) {
    problems.push(`Rules Manager: ${squeezed} rows are shorter than what they hold`);
  }
  await check_dialog(page, "Conditional Formatting Rules Manager", problems);

  await page.evaluate(() =>
    window.__sheetwriteSpreadsheetGrid?.applyTransaction({
      patches: [1, 2, 3].map((index) => ({
        op: "setNamedRange" as const,
        namedRange: { name: `Name_${index}`, formula: `=Sales!$G$2:$G$${index + 2}` },
      })),
    }),
  );
  await ribbon_command(page, { tab: "Formulas", group: "Defined Names", command: "Name Manager" });
  const names = page.locator(OPEN_PANEL);
  await expect(names).toBeVisible();
  for (const problem of await overflowing_controls(page, OPEN_PANEL)) {
    problems.push(`Name Manager: ${problem}`);
  }
  for (const problem of await indented_headings(page, OPEN_PANEL)) {
    problems.push(`Name Manager: ${problem}`);
  }
  // A row's pick button and its delete button, and a selected row's pick
  // button and its editor's fields, are separate targets.
  for (const problem of await overlapping_controls(page, OPEN_PANEL)) {
    problems.push(`Name Manager: ${problem}`);
  }
  await names.getByRole("button", { name: /^Edit Name_2 / }).click();
  for (const problem of await overlapping_controls(page, OPEN_PANEL)) {
    problems.push(`Name Manager, Name_2 selected: ${problem}`);
  }
  await page.keyboard.press("Escape");

  // A 12-hour date and time: the date picker with its calendar, time fields
  // and AM/PM, under the cell editor.
  const picker = ".sheetwrite-date-picker";
  await page.evaluate(() => {
    const grid = window.__sheetwriteSpreadsheetGrid;
    if (!grid) throw new Error("the spreadsheet grid is unavailable");
    // The last column holds numbers; a text column's entry stays text, so it has no picker.
    const addr = { sheet: grid.getActiveSheet(), row: 1, col: 6 };
    grid.applyTransaction({
      patches: [
        {
          op: "set",
          addr,
          value: { kind: "literal", value: 46_349.6 },
          style: { numberFormat: { code: "m/d/yyyy h:mm:ss AM/PM" } },
        },
      ],
    });
    grid.setSelection({ kind: "cell", addr });
    grid.beginEdit(1, 6);
  });
  await expect(page.locator(picker)).toBeVisible();
  for (const problem of [
    ...(await overflowing_controls(page, picker)),
    ...(await overlapping_controls(page, picker)),
  ]) {
    problems.push(`Date picker: ${problem}`);
  }
  return problems;
}

/** The pairs of controls under `surface` whose boxes cross, neither inside the other. */
async function overlapping_controls(page: Page, surface: string): Promise<string[]> {
  return page.evaluate(
    ({ selector, controls }) => {
      const name = (element: Element): string =>
        element.getAttribute("aria-label") ?? element.textContent?.trim().slice(0, 24) ?? "";
      const shown = [...document.querySelectorAll(`${selector} :is(${controls})`)]
        .map((element) => ({ element, box: element.getBoundingClientRect() }))
        .filter(({ box }) => box.width > 0 && box.height > 0);
      const found: string[] = [];
      for (const [index, a] of shown.entries()) {
        for (const b of shown.slice(index + 1)) {
          if (a.element.contains(b.element) || b.element.contains(a.element)) continue;
          const across = Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left);
          const down = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top);
          if (across > 1 && down > 1)
            found.push(`"${name(a.element)}" crosses "${name(b.element)}"`);
        }
      }
      return found;
    },
    { selector: surface, controls: CONTROLS },
  );
}

/**
 * The section headings under `surface` whose text does not start at the left
 * edge of what follows them, as a panel's fields and lists do.
 */
async function indented_headings(page: Page, surface: string): Promise<string[]> {
  return page.evaluate(
    ({ selector, slack }) => {
      const found: string[] = [];
      for (const heading of document.querySelectorAll(`${selector} .sheetwrite-panel-heading`)) {
        // What it heads is the next shown element: a list's "No names yet"
        // note is hidden while the list has entries.
        let next = heading.nextElementSibling;
        while (next !== null && next.getBoundingClientRect().width === 0) {
          next = next.nextElementSibling;
        }
        if (next === null || heading.getBoundingClientRect().width === 0) continue;
        const text = document.createRange();
        text.selectNodeContents(heading);
        const start = text.getBoundingClientRect().left;
        const edge = next.getBoundingClientRect().left;
        if (Math.abs(start - edge) > slack) {
          found.push(
            `heading "${heading.textContent?.trim()}" starts ${(start - edge).toFixed(1)} px from what it heads`,
          );
        }
      }
      return found;
    },
    { selector: surface, slack: 1 },
  );
}

async function pivot_problems(page: Page): Promise<string[]> {
  await page.goto("/showcases/analysis/");
  await expect
    .poll(() => page.evaluate(() => Boolean(window.__sheetwriteAnalysisGrid)), {
      timeout: BOOT_TIMEOUT_MS,
    })
    .toBe(true);
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  await page.evaluate(() => {
    const grid = window.__sheetwriteAnalysisGrid;
    if (!grid) throw new Error("the analysis grid is unavailable");
    grid.setSelection({ kind: "cell", addr: { sheet: "summary", row: 2, col: 1 } });
    grid.actions.showPivotFields();
  });
  const panel = page.locator(OPEN_PANEL);
  await expect(panel).toBeVisible();
  const problems = [
    ...(await overflowing_controls(page, OPEN_PANEL)),
    ...(await indented_headings(page, OPEN_PANEL)),
  ].map((problem) => `PivotTable Fields: ${problem}`);
  const open_entry = async (area: string, settings: string): Promise<void> => {
    await panel
      .getByRole("button", { name: new RegExp(` in ${area} actions$`) })
      .first()
      .click();
    await page.getByRole("menuitem", { name: settings, exact: true }).click();
  };
  // A value field's settings are Excel's Value Field Settings dialog.
  await open_entry("Values", "Value Field Settings…");
  await check_dialog(page, "Value Field Settings", problems);
  // A row field's settings form opens under its entry, in the panel.
  await open_entry("Rows", "Field Settings…");
  await expect(panel.getByRole("button", { name: "OK", exact: true })).toBeVisible();
  for (const problem of await overflowing_controls(page, OPEN_PANEL)) {
    problems.push(`Field Settings…: ${problem}`);
  }
  await page.keyboard.press("Escape");
  await ribbon_command(page, {
    tab: "PivotTable Analyze",
    group: "PivotTable",
    command: "Options",
  });
  await check_dialog(page, "PivotTable Options", problems);
  return problems;
}

async function open_analysis(page: Page): Promise<void> {
  await page.goto("/showcases/analysis/");
  await expect
    .poll(() => page.evaluate(() => Boolean(window.__sheetwriteAnalysisGrid)), {
      timeout: BOOT_TIMEOUT_MS,
    })
    .toBe(true);
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
}

test("a side panel's OK and Cancel stay whole in view while its form scrolls @portability", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 640 });
  await open_analysis(page);
  await page.evaluate(() =>
    window.__sheetwriteAnalysisGrid?.setSelection({
      kind: "cell",
      addr: { sheet: "summary", row: 5, col: 1 },
    }),
  );
  await ribbon_command(page, { tab: "Insert", group: "Filters", command: "Slicer" });
  const panel = page.locator(OPEN_PANEL);
  const ok = panel.getByRole("button", { name: "OK", exact: true });
  await expect(ok).toBeAttached();
  const fit = await ok.evaluate((button) => {
    const body = button.closest(".sheetwrite-panel-body");
    if (!body) throw new Error("the OK button is outside the panel body");
    const view = body.getBoundingClientRect();
    const box = button.getBoundingClientRect();
    return {
      scrolls: body.scrollHeight > body.clientHeight,
      hidden: Math.max(0, box.bottom - view.bottom),
    };
  });
  // The Insert Slicers list is longer than the panel, so the body scrolls.
  expect(fit.scrolls).toBe(true);
  expect(fit.hidden).toBeLessThanOrEqual(SLACK_PX);
});

test.describe("on a phone with a touch screen", () => {
  test.use({ viewport: PHONE, hasTouch: true, isMobile: true });

  test("a dialog's tab strip that hides a tab fades that end @portability", async ({ page }) => {
    await open_analysis(page);
    // The pivot's contextual tab appears, and the ribbon folds it into More
    // tabs on its next frames.
    await page.evaluate(async () => {
      window.__sheetwriteAnalysisGrid?.setSelection({
        kind: "cell",
        addr: { sheet: "summary", row: 2, col: 1 },
      });
      for (let frame = 0; frame < 2; frame++) {
        await new Promise((resolve) => requestAnimationFrame(resolve));
      }
    });
    await ribbon_command(page, {
      tab: "PivotTable Analyze",
      group: "PivotTable",
      command: "Options",
    });
    const strip = page.getByRole("dialog", { name: "PivotTable Options" }).getByRole("tablist");
    await expect(strip).toBeVisible();
    // The strip either shows every tab whole or marks its cut end, which the
    // stylesheet fades.
    const cut = await strip.evaluate((list) => {
      const view = list.getBoundingClientRect();
      const partial = [...list.querySelectorAll("[role=tab]")].some((tab) => {
        const box = tab.getBoundingClientRect();
        return box.left < view.right - 1 && box.right > view.right + 1;
      });
      return { partial, faded: (list.getAttribute("data-more") ?? "").split(" ").includes("end") };
    });
    expect(cut.partial ? cut.faded : true).toBe(true);
  });

  test("a timeline's band that cuts a period fades that end @portability", async ({ page }) => {
    await open_analysis(page);
    const band = page.locator(".sheetwrite-timeline-band").first();
    await band.waitFor();
    // Two years of months do not fit a phone's timeline, so the band scrolls.
    const cut = await band.evaluate((element) => {
      const view = element.getBoundingClientRect();
      const partial = [...element.querySelectorAll("[role=option]")].some((period) => {
        const box = period.getBoundingClientRect();
        return box.left < view.right - 1 && box.right > view.right + 1;
      });
      return {
        partial,
        faded:
          (element.getAttribute("data-more") ?? "").split(" ").includes("end") &&
          getComputedStyle(element).maskImage !== "none",
      };
    });
    expect(cut).toEqual({ partial: true, faded: true });
  });

  test("dialog and panel controls stay inside their parents", async ({ page }) => {
    test.setTimeout(AUDIT_TIMEOUT_MS);
    const problems = await spreadsheet_problems(page);
    expect(await page.evaluate(() => matchMedia("(pointer: coarse)").matches)).toBe(true);
    problems.push(...(await pivot_problems(page)));
    expect(problems).toEqual([]);
  });
});

test("on a desktop, dialog and panel controls stay inside their parents", async ({ page }) => {
  test.setTimeout(AUDIT_TIMEOUT_MS);
  await page.setViewportSize(DESKTOP);
  const problems = await spreadsheet_problems(page);
  problems.push(...(await pivot_problems(page)));
  expect(problems).toEqual([]);
});
