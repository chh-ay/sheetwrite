import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures.js";

// The name box and formula bar are public pieces (`@sheetwrite/core/shell`)
// that hosts mount in their own markup, with no `.sheetwrite-shell` around
// them. Core's stylesheets alone must keep them one control high and one line.

/** The control height under a fine pointer at the default text size. */
const CONTROL_HEIGHT_PX = 32;
/** shell.css sizes the name box to 3.5 control heights under a fine pointer. */
const NAME_BOX_WIDTH_PX = 3.5 * CONTROL_HEIGHT_PX;
/** Longer than the field is wide, so a wrapping field would grow a line. */
const LONG_FORMULA = `=SUM(${Array.from({ length: 40 }, (_, index) => `A${index + 1}`).join(",")})`;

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

test("the name box and formula bar keep their one-line size outside the shell @fixture", async ({
  page,
}) => {
  await page.goto("/test/formula-controls/");
  await expect(page.locator("[data-mounted]")).toBeAttached({ timeout: 30_000 });
  expect(await page.locator(".sheetwrite-shell").count()).toBe(0);

  const name_box = await field_look(page, ".sheetwrite-shell-namebox");
  expect(name_box.width).toBeCloseTo(NAME_BOX_WIDTH_PX, 0);
  expect(name_box.height).toBeCloseTo(CONTROL_HEIGHT_PX, 0);

  const formula = await field_look(page, ".sheetwrite-shell-formula");
  expect(formula.height).toBeCloseTo(CONTROL_HEIGHT_PX, 0);
  expect(formula.resize).toBe("none");

  // One line of text stays one line, however long, as inside the shell.
  await page.locator(".sheetwrite-shell-formula").fill(LONG_FORMULA);
  expect((await field_look(page, ".sheetwrite-shell-formula")).height).toBeCloseTo(
    CONTROL_HEIGHT_PX,
    0,
  );
});

test("Enter in the name box gives the grid the keys outside the shell, as Excel does @fixture", async ({
  page,
}) => {
  await page.goto("/test/formula-controls/");
  await expect(page.locator("[data-mounted]")).toBeAttached({ timeout: 30_000 });
  const name_box = page.locator(".sheetwrite-shell-namebox");

  await name_box.fill("A2");
  await name_box.press("Enter");
  await expect(page.locator(".sheetwrite")).toBeFocused();
  await expect(name_box).toHaveValue("A2");
});
