import { expect, test, type Page } from "@playwright/test";

import { run_checks } from "../../scripts/ui-sweep/common.mjs";

/** What the sweep's `check` finds, on a page of `body` alone. */
async function found(page: Page, check: string, body: string): Promise<string[]> {
  await page.setViewportSize({ width: 800, height: 600 });
  await page.setContent(`<!doctype html><body style="margin: 0">${body}</body>`);
  await page.evaluate(() => document.querySelector<HTMLElement>("[popover]")?.showPopover());
  const findings = await run_checks(page, {
    touch: false,
    theme: "light",
    scope: null,
  });
  return findings.filter((finding) => finding.check === check).map((finding) => finding.element);
}

// A flyout half over a short panel that hides its overflow.
const panel = (panel_style: string, flyout: string) => `
  <div style="overflow: hidden; width: 300px; height: 60px; ${panel_style}">
    ${flyout}
  </div>`;
const fixed_flyout = `
  <div style="position: fixed; top: 40px; left: 20px; width: 200px">
    <button type="button" style="height: 40px">Data Table</button>
  </div>`;

test("a fixed flyout is not cut by an overflow that does not hold it", async ({ page }) => {
  expect(await found(page, "label-clipped", panel("", fixed_flyout))).toEqual([]);
});

test("a fixed flyout is cut by the transformed panel that holds it", async ({ page }) => {
  expect(
    await found(page, "label-clipped", panel("transform: translateX(0)", fixed_flyout)),
  ).toEqual(['button "Data Table"']);
});

test("an open popover that shows its overflow is not cut by its ancestors'", async ({ page }) => {
  const popover = `
    <div popover="manual" style="inset: auto; top: 40px; left: 20px; margin: 0; padding: 0; border: 0; overflow: visible">
      <button type="button" style="height: 40px">Data Table</button>
    </div>`;
  expect(await found(page, "label-clipped", panel("", popover))).toEqual([]);
});

// A tab row whose selected tab is squeezed to `width` beside status text.
const tab_row = (name: string, width: number) => `
  <div role="tablist" style="display: flex; width: 400px; font: 16px sans-serif">
    <button role="tab" aria-selected="true" type="button"
      style="width: ${width}px; height: 44px; padding: 0 8px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis">${name}</button>
    <span>Calculating…</span>
  </div>`;

test("the selected tab cut to its first letter is found", async ({ page }) => {
  expect(await found(page, "active-tab-cut", tab_row("Sales", 30))).toEqual([
    'button[role=tab] "Sales"',
  ]);
});

test("a long selected tab name may be cut after its first characters", async ({ page }) => {
  expect(await found(page, "active-tab-cut", tab_row("Quarterly revenue by region", 140))).toEqual(
    [],
  );
});
