import { CAPABILITY_OWNERS } from "../../docs/src/showcases/capabilities.js";
import { expect, test } from "./fixtures.js";

test("the hub lists every showcase, shows the selected one's sheet whole beside the list, and loads no workbook before the page has", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  await page.goto("/showcases/");
  await expect(
    page.getByRole("navigation", { name: "Site" }).getByRole("link", { name: "Showcases" }),
  ).toHaveAttribute("aria-current", "page");
  await expect(page.locator("main h1")).toHaveText("Showcases");

  // Every showcase owns at least one row, every row's address resolves, and
  // the whole list is in the first screen, above the sheet tabs.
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
  const tabs = await page.getByRole("navigation", { name: "Site" }).boundingBox();
  const below_the_fold = await rows.evaluateAll(
    (links, fold) =>
      links
        .filter((link) => link.getBoundingClientRect().bottom > fold)
        .map((link) => link.textContent),
    tabs?.y ?? 0,
  );
  expect(below_the_fold).toEqual([]);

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

  // The framed page is the sheet alone, whole: no site frame, no ribbon, and
  // the pivot's last row, its chart, its slicer and its timeline inside the frame.
  const framed = page.frameLocator("main iframe");
  await expect(framed.getByRole("banner")).toBeHidden();
  await expect(framed.getByRole("navigation", { name: "Site" })).toBeHidden();
  await expect(framed.locator(".sheetwrite-shell-toolbar-row")).toBeHidden();
  await expect(framed.locator(".sw-showcase__demo canvas").first()).toBeVisible();
  const framing = await framed.locator("canvas.sheetwrite-canvas").evaluate((canvas) => {
    const grid = window.__sheetwriteAnalysisGrid;
    if (grid === undefined) return "no grid";
    const sheet = grid.getActiveSheet();
    const box = canvas.getBoundingClientRect();
    let last_row = 0;
    for (let row = 0; row < 100; row++) {
      if (grid.getCellText({ sheet, row, col: 0 }) !== "") last_row = row;
    }
    // The cell at the canvas's foot, past the row numbers: under the pivot's last row.
    const foot = grid.getCellAtPoint(box.left + 120, box.bottom - 24);
    const cut_objects = [...document.querySelectorAll(".sheetwrite-object")].filter((object) => {
      const rect = object.getBoundingClientRect();
      return rect.right > box.right || rect.bottom > box.bottom;
    });
    return {
      rows: last_row + 1,
      rows_fit: foot === null || foot.row > last_row,
      objects: document.querySelectorAll(".sheetwrite-object").length,
      cut_objects: cut_objects.length,
    };
  });
  expect(framing).toEqual({ rows: 27, rows_fit: true, objects: 3, cut_objects: 0 });

  // Pressing a row selects it and stays on the page; the preview names it and runs it.
  const named = (name: string) => rows.filter({ has: page.getByText(name, { exact: true }) });
  const formulas = named("Formulas");
  await formulas.click();
  await expect(page).toHaveURL(/\/showcases\/$/);
  await expect(formulas).toHaveAttribute("aria-current", "true");
  await expect(preview.locator("[data-preview-title]")).toHaveText("Formulas");
  await expect(preview.getByRole("link", { name: "Open showcase" })).toHaveAttribute(
    "href",
    "/showcases/formulas/",
  );
  await expect(preview).toHaveAttribute("data-state", "live", { timeout: 30_000 });
  await expect(frame).toHaveAttribute("src", /\/showcases\/formulas\/\?embed=1$/);

  // The arrow keys move the selection with the focus, which shows its ring.
  await formulas.focus();
  await page.keyboard.press("ArrowDown");
  const next_row = named("Pivot tables");
  await expect(next_row).toBeFocused();
  await expect(next_row).toHaveAttribute("aria-current", "true");
  expect(
    await next_row.evaluate((row) => {
      const style = getComputedStyle(row);
      return style.outlineStyle !== "none" && Number.parseFloat(style.outlineWidth) > 0;
    }),
  ).toBe(true);

  // A framework workbench is its own page: no frame runs it, and the preview
  // shows its picture, in the site's theme.
  await named("React").click();
  await expect(preview.locator("[data-preview-title]")).toHaveText("React");
  await expect(frame).toHaveCount(0);
  const theme = await page.locator("html").getAttribute("data-theme");
  const other_theme = theme === "light" ? "dark" : "light";
  const still = (of_theme: string) => preview.locator(`img[data-preview-still="${of_theme}"]`);
  await expect(still(theme ?? "")).toBeVisible();
  await expect(still(theme ?? "")).toHaveAttribute("alt", /React showcase/);
  await expect(still(theme ?? "")).toHaveAttribute("src", new RegExp(`/react-${theme}\\.avif$`));
  await expect(still(other_theme)).toBeHidden();
  await page.locator("[data-theme-toggle]").first().click();
  await expect(still(other_theme)).toBeVisible();
  await expect(still(theme ?? "")).toBeHidden();

  // Pressing the selected row opens its page.
  await formulas.click();
  await expect(page).toHaveURL(/\/showcases\/$/);
  await formulas.click();
  await expect(page).toHaveURL(/\/showcases\/formulas\/$/);
});

test("on a phone the hub is the list alone: each row says what its showcase is, is a touch target, and opens it", async ({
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
