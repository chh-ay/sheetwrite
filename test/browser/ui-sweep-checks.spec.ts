import { expect, test, type Page } from "@playwright/test";

import { run_checks } from "../../scripts/ui-sweep/common.mjs";

/** The labels the sweep finds cut, on a page of `body` alone. */
async function clipped_labels(page: Page, body: string): Promise<string[]> {
  await page.setViewportSize({ width: 800, height: 600 });
  await page.setContent(`<!doctype html><body style="margin: 0">${body}</body>`);
  await page.evaluate(() => document.querySelector<HTMLElement>("[popover]")?.showPopover());
  const findings = await run_checks(page, {
    touch: false,
    theme: "light",
    scope: null,
  });
  return findings
    .filter((finding) => finding.check === "label-clipped")
    .map((finding) => finding.element);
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
  expect(await clipped_labels(page, panel("", fixed_flyout))).toEqual([]);
});

test("a fixed flyout is cut by the transformed panel that holds it", async ({ page }) => {
  expect(await clipped_labels(page, panel("transform: translateX(0)", fixed_flyout))).toEqual([
    'button "Data Table"',
  ]);
});

test("an open popover that shows its overflow is not cut by its ancestors'", async ({ page }) => {
  const popover = `
    <div popover="manual" style="inset: auto; top: 40px; left: 20px; margin: 0; padding: 0; border: 0; overflow: visible">
      <button type="button" style="height: 40px">Data Table</button>
    </div>`;
  expect(await clipped_labels(page, panel("", popover))).toEqual([]);
});
