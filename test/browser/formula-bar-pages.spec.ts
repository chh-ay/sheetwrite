import { expect, test } from "./fixtures.js";

// Every docs page with a formula bar shows it one control high and one line,
// whether the page mounts it in a `.sheetwrite-shell` or in its own markup.

/** The showcase and framework pages that mount a name box and formula bar. */
const PAGES = [
  "/showcases/analysis/",
  "/showcases/analysis/#dashboards",
  "/showcases/data-model/",
  "/showcases/formatting/",
  "/showcases/formula-assist/",
  "/showcases/formulas/",
  "/showcases/formulas/#functions",
  "/showcases/interoperability/",
  "/showcases/queries/",
  "/showcases/performance/#recalculation",
  "/showcases/data-tools/#sort",
  "/showcases/spreadsheet/",
  "/showcases/version-history/",
  "/svelte/",
  "/vanilla/",
] as const;

/** The control height under a fine pointer at the site's text size. */
const CONTROL_HEIGHT_PX = 32;
/** shell.css sizes the name box to four control heights under a fine pointer. */
const NAME_BOX_WIDTH_PX = 4 * CONTROL_HEIGHT_PX;

interface FormulaRow {
  readonly nameBox: { readonly width: number; readonly height: number };
  readonly formula: { readonly height: number; readonly resize: string; readonly wrap: string };
}

for (const path of PAGES) {
  test(`${path} shows a one-line name box and formula bar`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(path);
    const formula = page.locator(".sheetwrite-shell-formula").first();
    await formula.scrollIntoViewIfNeeded({ timeout: 30_000 });
    await expect(formula).toBeVisible();

    const rows: FormulaRow[] = await page.evaluate(() =>
      [...document.querySelectorAll<HTMLElement>(".sheetwrite-shell-formula")].map((field) => {
        const row = field.closest(".sheetwrite-formula-bar")?.parentElement;
        const name_box = row?.querySelector(".sheetwrite-name-box");
        if (!(name_box instanceof HTMLElement)) throw new Error("a formula bar has no name box");
        const name_box_rect = name_box.getBoundingClientRect();
        const style = getComputedStyle(field);
        return {
          nameBox: { width: name_box_rect.width, height: name_box_rect.height },
          formula: {
            height: field.getBoundingClientRect().height,
            resize: style.resize,
            wrap: style.whiteSpace,
          },
        };
      }),
    );
    expect(rows.length).toBeGreaterThan(0);
    for (const row of rows) {
      expect(row).toEqual({
        nameBox: { width: NAME_BOX_WIDTH_PX, height: CONTROL_HEIGHT_PX },
        formula: { height: CONTROL_HEIGHT_PX, resize: "none", wrap: "pre" },
      });
    }
  });
}
