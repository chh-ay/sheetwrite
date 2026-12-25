import { CAPABILITY_OWNERS } from "../../docs/src/showcases/capabilities.js";
import { expect, test } from "./fixtures.js";

test("the hub lists every showcase, each address opens, and its picture follows the site's theme", async ({
  page,
}) => {
  await page.goto("/showcases/");
  const rows = page.locator("main a.sw-hub-row");
  const listed = await rows.evaluateAll((links) => [
    ...new Set(links.map((link) => link.dataset.owner)),
  ]);
  expect(listed.sort()).toEqual(CAPABILITY_OWNERS.map((owner) => owner.id).sort());
  const addresses = await rows.evaluateAll((links) => [
    ...new Set(
      links.map((link) => new URL(link.getAttribute("href") ?? "", location.href).pathname),
    ),
  ]);
  for (const address of addresses) {
    expect((await page.request.get(address)).ok(), address).toBe(true);
  }

  const picture = (theme: string) => rows.first().locator(`img[data-theme-picture="${theme}"]`);
  await page.locator("html").evaluate((root) => root.setAttribute("data-theme", "light"));
  await expect(picture("light")).toBeVisible();
  await expect(picture("dark")).toBeHidden();
  await page.locator("[data-theme-toggle]").first().click();
  await expect(picture("dark")).toBeVisible();
  await expect(picture("light")).toBeHidden();
});

test("on a phone the hub is the list alone: each row says what its showcase is, is a touch target, and opens it", async ({
  page,
}) => {
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/showcases/");
    await page.waitForLoadState("load");
    const rows = page.locator("main a.sw-hub-row");
    const faults = await rows.evaluateAll((links) =>
      links.flatMap((link) => {
        const box = link.getBoundingClientRect();
        const summary = link.querySelector(".sw-hub-row__summary");
        const clipped = [link, ...link.querySelectorAll("*")].some(
          (element) => element.scrollWidth > element.clientWidth + 1,
        );
        const name = link.querySelector(".sw-hub-row__name")?.textContent ?? "";
        return [
          box.height < 44 ? `${name}: ${box.height}px tall` : "",
          summary === null || summary.getClientRects().length === 0 ? `${name}: no summary` : "",
          clipped ? `${name}: clipped` : "",
          box.right > innerWidth + 0.5 ? `${name}: past the screen` : "",
        ].filter((fault) => fault !== "");
      }),
    );
    expect(faults, `${width}px`).toEqual([]);
  }

  await page
    .locator("main a.sw-hub-row")
    .filter({ has: page.getByText("Charts", { exact: true }) })
    .click();
  await expect(page).toHaveURL(/\/showcases\/charts\/$/);
});
