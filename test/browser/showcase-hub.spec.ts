import { CAPABILITY_OWNERS } from "../../docs/src/showcases/capabilities.js";
import { expect, test } from "./fixtures.js";

test("the hub lists every showcase as a row, runs the selected one beside the list, and loads nothing before the page has", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/showcases/");
  await expect(
    page.getByRole("navigation", { name: "Site" }).getByRole("link", { name: "Showcases" }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.locator("main h1")).toHaveText("Every claim, running live.");

  // Every showcase owns at least one row, and every row's address resolves.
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

  // The preview opens on the pivot showcase, and its frame is asked for only
  // after the page has loaded. It is a view: it takes no focus and no pointer.
  const preview = page.getByRole("complementary", { name: "Preview of the selected showcase" });
  await expect(preview.locator("[data-preview-title]")).toHaveText("Pivot tables");
  const frame = preview.locator("iframe");
  await expect(preview).toHaveAttribute("data-state", "live", { timeout: 30_000 });
  await expect(frame).toHaveAttribute("src", /\/showcases\/analysis\/\?embed=1$/);
  await expect(frame).toHaveAttribute("inert", "");
  const framed_before_load = await page.evaluate(() => {
    const [navigation] = performance.getEntriesByType("navigation");
    const loaded =
      navigation instanceof PerformanceNavigationTiming ? navigation.loadEventStart : 0;
    return performance
      .getEntriesByType("resource")
      .filter((entry) => entry.name.includes("embed") && entry.startTime < loaded)
      .map((entry) => entry.name);
  });
  expect(framed_before_load).toEqual([]);
  // The framed page is the demo alone: no site header, and the app has painted.
  const framed = page.frameLocator("main iframe");
  await expect(framed.locator(".sw-header")).toBeHidden();
  await expect(framed.locator(".sw-showcase__demo canvas").first()).toBeVisible({
    timeout: 30_000,
  });

  // Resting the pointer on a row selects it; the preview names it and runs it.
  const named = (name: string) => rows.filter({ has: page.getByText(name, { exact: true }) });
  const formulas = named("Formulas");
  await formulas.hover();
  await expect(formulas).toHaveAttribute("aria-current", "true");
  await expect(preview.locator("[data-preview-title]")).toHaveText("Formulas");
  await expect(preview.getByRole("link", { name: "Open the showcase" })).toHaveAttribute(
    "href",
    "/showcases/formulas/",
  );
  await expect(frame).toHaveAttribute("src", /\/showcases\/formulas\/\?embed=1$/);

  // A row reached from the keyboard is selected and shows its focus ring, and
  // the frame is not a stop on the way to the next row.
  await formulas.focus();
  await page.keyboard.press("Tab");
  const next_row = named("Pivot tables");
  await expect(next_row).toBeFocused();
  await expect(next_row).toHaveAttribute("aria-current", "true");
  expect(
    await next_row.evaluate((row) => {
      const style = getComputedStyle(row);
      return style.outlineStyle !== "none" && Number.parseFloat(style.outlineWidth) > 0;
    }),
  ).toBe(true);

  // A framework workbench is its own page: its row is listed, no frame runs
  // it, and the preview shows its picture, in the site's theme.
  const react = named("React");
  await react.focus();
  await expect(preview.locator("[data-preview-title]")).toHaveText("React");
  await expect(frame).toHaveCount(0);
  const still = preview.locator("img[data-preview-still]");
  await expect(still).toBeVisible();
  await expect(still).toHaveAttribute("alt", /React showcase/);
  const theme = await page.locator("html").getAttribute("data-theme");
  const other_theme = theme === "light" ? "dark" : "light";
  await expect(still).toHaveAttribute("src", new RegExp(`/react-${theme}\\.avif$`));
  await page.locator("[data-theme-toggle]").first().click();
  await expect(still).toHaveAttribute("src", new RegExp(`/react-${other_theme}\\.avif$`));
  await expect(still).toBeVisible();
  await formulas.focus();
  await expect(still).toBeHidden();

  // Following a row opens its page.
  await formulas.click();
  await expect(page).toHaveURL(/\/showcases\/formulas\/$/);
});

test("on a phone the hub is the list alone: each row says what to do, is a touch target, and nothing clips", async ({
  page,
}) => {
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await page.goto("/showcases/");
    await page.waitForLoadState("load");
    const rows = page.locator("main a.sw-hub-row");
    await expect(page.locator(".sw-hub-preview")).toBeHidden();
    await expect(page.locator("main iframe")).toHaveCount(0);
    const faults = await rows.evaluateAll((links) =>
      links.flatMap((link) => {
        const box = link.getBoundingClientRect();
        const proof = link.querySelector(".sw-hub-row__proof");
        const clipped = [link, ...link.querySelectorAll("*")].some(
          (element) => element.scrollWidth > element.clientWidth + 1,
        );
        const name = link.querySelector("strong")?.textContent ?? "";
        return [
          box.height < 44 ? `${name}: ${box.height}px tall` : "",
          proof === null || proof.getClientRects().length === 0 ? `${name}: no proof line` : "",
          clipped ? `${name}: clipped` : "",
          box.right > innerWidth + 0.5 ? `${name}: past the screen` : "",
        ].filter((fault) => fault !== "");
      }),
    );
    expect(faults, `${width}px`).toEqual([]);
  }
});
