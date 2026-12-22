import type { Page } from "@playwright/test";

import type { Grid } from "../../packages/core/src/types.js";
import { expect, nextFrames, test } from "./fixtures.js";

// Excel's worksheet slicer on the Analysis showcase's pivot, driven with a
// real pointer: the floating object's buttons, their hit areas and their
// touch size, which the unit tests cannot reach.

declare global {
  interface Window {
    __sheetwriteAnalysisGrid?: Grid;
  }
}

const SUMMARY = "summary";
/** Columns from the Region slicer's anchor to past its far side. */
const SLICER_COLUMNS = 6;

/** Opens the Summary sheet and brings its Region slicer into view with the name box. */
async function region_slicer(page: Page): Promise<void> {
  await page.goto("/showcases/analysis/");
  // A narrow window shows one step at a time; this one may wait behind the pager.
  await expect(
    page.getByRole("button", { name: "Go to the order", includeHidden: true }),
  ).toBeEnabled({ timeout: 30_000 });
  await page.getByRole("tab", { name: "Summary sheet", exact: true }).click();
  const anchor = await page.evaluate(
    (sheet) =>
      window.__sheetwriteAnalysisGrid?.getSlicers(sheet).find((slicer) => slicer.kind === "slicer")
        ?.anchor,
    SUMMARY,
  );
  if (!anchor) throw new Error("the Summary sheet has no slicer");
  // Selecting the slicer's anchor cell scrolls its top into view.
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill(`${String.fromCharCode(65 + anchor.col)}${anchor.row + 1}`);
  await name_box.press("Enter");
  await nextFrames(page);
  // A grid narrower than the slicer's reach cuts it at its edge: a cell past
  // the slicer's far side scrolls it whole into view.
  const cut = await page.evaluate(() => {
    const slicer = document.querySelector(".sheetwrite-slicer")?.getBoundingClientRect();
    const view = document.querySelector(".sheetwrite-viewport")?.getBoundingClientRect();
    return slicer !== undefined && view !== undefined && slicer.right > view.right;
  });
  if (cut) {
    await name_box.fill(
      `${String.fromCharCode(65 + anchor.col + SLICER_COLUMNS)}${anchor.row + 1}`,
    );
    await name_box.press("Enter");
  }
}

/**
 * Opens the Summary sheet and selects its Region slicer: the name box
 * scrolls the grid under it and `right` columns past its anchor, so the
 * slicer shows whole, then a press on its caption selects it. The press is
 * retried until the slicer is selected, as the grid scrolls on the next frame.
 */
async function select_region_slicer(page: Page, right: number): Promise<void> {
  await region_slicer(page);
  const anchor = await page.evaluate(
    (sheet) =>
      window.__sheetwriteAnalysisGrid?.getSlicers(sheet).find((slicer) => slicer.kind === "slicer")
        ?.anchor,
    SUMMARY,
  );
  if (!anchor) throw new Error("the Summary sheet has no slicer");
  const name_box = page.getByRole("combobox", { name: "Cell reference" });
  await name_box.fill(`${String.fromCharCode(65 + anchor.col + right)}${anchor.row + 9}`);
  await name_box.press("Enter");
  const touch = await page.evaluate(() => matchMedia("(pointer: coarse)").matches);
  await expect(async () => {
    const caption = await page
      .locator(".sheetwrite-slicer .sheetwrite-slicer-caption")
      .first()
      .boundingBox();
    if (caption === null) throw new Error("the slicer has no caption");
    const [x, y] = [caption.x + 10, caption.y + caption.height / 2];
    await (touch ? page.touchscreen.tap(x, y) : page.mouse.click(x, y));
    await expect(page.locator(".sheetwrite-object[data-selected]").first()).toHaveAttribute(
      "aria-label",
      /slicer$/,
      { timeout: 1_000 },
    );
  }).toPass({ timeout: 15_000 });
}

/**
 * Picks a contextual ribbon tab once the ribbon shows it, from More tabs when
 * the tab row has no room for it. A tab moved into More tabs is not drawn,
 * so the lookup includes hidden tabs.
 */
async function ribbon_tab(page: Page, name: string): Promise<void> {
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  const tab = ribbon.getByRole("tab", { name, exact: true, includeHidden: true });
  await expect.poll(() => tab.evaluate((element: HTMLElement) => !element.hidden)).toBe(true);
  await nextFrames(page);
  if (await tab.isVisible()) await tab.click();
  else {
    await ribbon.getByRole("button", { name: "More tabs" }).click();
    await page.getByRole("menuitem", { name, exact: true }).click();
  }
}

// The showcase places the slicer right of its chart, which needs a desktop width.
test.use({ viewport: { width: 1440, height: 900 } });

test("filters the pivot from a slicer button, adds an item with Ctrl+click and clears the filter", async ({
  page,
}) => {
  await region_slicer(page);
  const items = page.locator(".sheetwrite-slicer .sheetwrite-slicer-item");
  await expect(items.first()).toBeVisible();
  const count = await items.count();
  expect(count).toBeGreaterThan(1);

  const kept = () =>
    page.evaluate(
      (sheet) => window.__sheetwriteAnalysisGrid?.getPivots(sheet)[0]?.filters?.[0]?.values.length,
      SUMMARY,
    );
  await items.nth(0).click();
  await expect.poll(kept).toBe(1);
  await items.nth(1).click({ modifiers: ["ControlOrMeta"] });
  await expect.poll(kept).toBe(2);
  await expect(items.nth(1)).toHaveAttribute("aria-selected", "true");

  // The timeline beside it has its own Clear Filter.
  await page.locator(".sheetwrite-slicer").getByRole("button", { name: "Clear Filter" }).click();
  await expect.poll(kept).toBeUndefined();
});

test("Slicer › Buttons › Width shows the buttons' width while the width is automatic", async ({
  page,
}) => {
  await region_slicer(page);
  const region = page.locator(".sheetwrite-slicer").first();
  await region.locator(".sheetwrite-slicer-caption").click();
  const ribbon = page.getByRole("region", { name: "Ribbon" });
  await ribbon.getByRole("tab", { name: "Slicer", exact: true }).click();
  const width = ribbon.locator('[data-command="slicerButtonWidth"] input');
  if (!(await width.isVisible())) await ribbon.getByRole("button", { name: "Buttons" }).click();
  // Excel's box shows the width the buttons have, in inches (the unit shows
  // after the box), though the slicer saves none until one is typed.
  const drawn = await region
    .locator(".sheetwrite-slicer-item")
    .first()
    .evaluate((button) => button.getBoundingClientRect().width);
  // The showcase opens zoomed out to fit its sheet, and the box shows the
  // width at 100%.
  const zoom = await page.evaluate(() => window.__sheetwriteAnalysisGrid?.getZoom() ?? 1);
  await expect(width).toHaveValue((drawn / zoom / 96).toFixed(2));
  const saved = await page.evaluate(
    (sheet) =>
      window.__sheetwriteAnalysisGrid?.getSlicers(sheet).find((slicer) => slicer.kind === "slicer"),
    SUMMARY,
  );
  expect(saved !== undefined && "buttonWidth" in saved).toBe(false);
});

test.describe("in a narrow desktop window", () => {
  test.use({ viewport: { width: 680, height: 700 } });

  test("a folded Slicer group's fields open beside the ribbon, inside the window, lined up", async ({
    page,
  }) => {
    await select_region_slicer(page, 0);
    await ribbon_tab(page, "Slicer");
    const ribbon = page.getByRole("region", { name: "Ribbon" });
    // The Buttons group folds at this width, into its own button or More.
    const buttons = ribbon.getByRole("button", { name: "Buttons", exact: true });
    await (
      (await buttons.isVisible()) ? buttons : ribbon.getByRole("button", { name: "More groups" })
    ).click();
    const popup = page.locator(".sheetwrite-ribbon-popup:has(.sheetwrite-ribbon-field)");
    await expect(popup).toBeVisible();
    // Not a phone's sheet: a popup, wholly inside the window.
    expect(await popup.getAttribute("data-layout")).toBeNull();
    const outside = await popup.evaluate((surface) => {
      const box = surface.getBoundingClientRect();
      const { clientWidth: client_width, clientHeight: client_height } = document.documentElement;
      return Math.max(-box.left, -box.top, box.right - client_width, box.bottom - client_height, 0);
    });
    expect(outside).toBeLessThan(1);
    const fields = await popup.locator(".sheetwrite-ribbon-field").evaluateAll((all) =>
      all.map((field) => {
        const label = field.querySelector("label")?.getBoundingClientRect();
        const box = field.querySelector("input")?.getBoundingClientRect();
        return [label?.left, box?.left, box?.width].map((value) => Math.round(value ?? -1));
      }),
    );
    expect(fields.length).toBeGreaterThanOrEqual(3);
    for (const column of [0, 1, 2]) {
      expect(new Set(fields.map((field) => field[column])).size).toBe(1);
    }
  });
});

test.describe("on touch", () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  test("gives every slicer button a 44 px target", async ({ page }) => {
    await region_slicer(page);
    const items = page.locator(".sheetwrite-slicer .sheetwrite-slicer-item");
    await expect(items.first()).toBeVisible();
    for (const box of await items.evaluateAll((buttons) =>
      buttons.map((button) => button.getBoundingClientRect().height),
    )) {
      expect(box).toBeGreaterThanOrEqual(44);
    }
  });

  test("the Slicer tab's More fills the screen with its fields lined up, each number box with Excel's spin buttons", async ({
    page,
  }) => {
    await select_region_slicer(page, 0);
    await ribbon_tab(page, "Slicer");
    await page
      .getByRole("region", { name: "Ribbon" })
      .getByRole("button", { name: "More groups" })
      .click();

    // A dialog over the whole screen, named for the tab, never off it.
    const sheet = page.getByRole("dialog", { name: "More groups" });
    await expect(sheet.getByRole("heading", { name: "Slicer" })).toBeVisible();
    const placed = await sheet.evaluate((surface) => {
      const box = surface.getBoundingClientRect();
      const { clientWidth: client_width, clientHeight: client_height } = document.documentElement;
      return [box.left, box.top, client_width - box.right, client_height - box.bottom].map(
        Math.round,
      );
    });
    expect(placed).toEqual([0, 0, 0, 0]);

    // Labels in one column and boxes in another, every box one width.
    const fields = await sheet.locator(".sheetwrite-ribbon-field").evaluateAll((all) =>
      all
        .filter((field) => field.querySelector("input")?.getBoundingClientRect().width)
        .map((field) => {
          const label = field.querySelector("label")?.getBoundingClientRect();
          const box = field.querySelector("input")?.getBoundingClientRect();
          return { label: label?.left, box: box?.left, width: box?.width };
        }),
    );
    expect(fields.length).toBeGreaterThanOrEqual(5);
    for (const key of ["label", "box", "width"] as const) {
      const values = fields.map((field) => Math.round(field[key] ?? -1));
      expect(new Set(values).size, `${key}: ${values.join(", ")}`).toBe(1);
    }

    // Button Height is a number in inches: Up adds Excel's hundredth of an
    // inch, and the spin buttons are whole targets.
    const height = sheet.getByRole("spinbutton", { name: "Height:" }).first();
    await expect(height).toHaveValue("0.26");
    await height.focus();
    await height.press("ArrowUp");
    await expect(height).toHaveValue("0.27");
    const spins = await sheet.locator(".sheetwrite-ribbon-spin").evaluateAll((buttons) =>
      buttons.map((button) => {
        const box = button.getBoundingClientRect();
        return Math.min(box.width, box.height);
      }),
    );
    expect(spins.length).toBeGreaterThan(0);
    expect(Math.min(...spins)).toBeGreaterThanOrEqual(44);
  });
});
