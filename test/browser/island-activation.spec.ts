import { expect, test } from "@playwright/test";

import { siteUrl, waitForHydration } from "./fixtures.js";

// An island hydrates on first use; its first input, on a fresh page, must act once:
// a key the browser turns into a click, or text typed into a field. @portability:
// each browser performs its own activation. Only page errors fail a run (WebKit
// logs a console error for prefetches over HTTP).

const FIXTURES = siteUrl("/test/islands/");
/** Longer than a replayed event's second toggle would take to close the list. */
const REPLAY_SETTLE_MS = 300;

for (const { name, role, label, keys, shown } of [
  { name: "button-enter", role: "button", label: "Press", keys: "Enter", shown: "presses: 1" },
  { name: "button-space", role: "button", label: "Press", keys: "Space", shown: "presses: 1" },
  { name: "link", role: "link", label: "Follow", keys: "Enter", shown: "presses: 1" },
  { name: "checkbox", role: "checkbox", label: "Check", keys: "Space", shown: "checked: true" },
  { name: "text", role: "textbox", label: "Type", keys: "abc", shown: "text: abc" },
] as const) {
  test(`@portability ${keys} on the ${name} fixture is the island's first input and acts once @fixture`, async ({
    page,
  }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(FIXTURES);
    const control = page
      .locator(".sw-activation-fixture", { has: page.getByTestId(`activation-${name}`) })
      .getByRole(role, { name: label });
    await control.focus();
    if (role === "textbox") await page.keyboard.type(keys);
    else await page.keyboard.press(keys);
    await expect(page.getByTestId(`activation-${name}`)).toHaveText(shown);
    if (role === "link") await expect(page).toHaveURL(/#followed$/u);
    if (role === "checkbox") await expect(control).toBeChecked();
    if (role === "textbox") await expect(control).toHaveValue(keys);
    expect(errors).toEqual([]);
  });
}

// Select.tsx keeps focus on its field and opens a list: each way to open it acts
// once when replayed. Each reload aborts lazy imports, which Firefox reports as
// page errors, so this test does not count them.
test("a select in an island opens once on an input made before its code arrives, then chooses @portability @fixture", async ({
  page,
}) => {
  await page.goto(FIXTURES);
  const field = page.getByRole("combobox", { name: "Choice" });
  const list = page.getByRole("listbox", { name: "Choice", includeHidden: true });
  for (const activation of ["Enter", " ", "ArrowDown", "click"] as const) {
    // Reload with the island's code held until the reader has acted.
    const { promise: released, resolve: release } = Promise.withResolvers<void>();
    await page.route(/\/assets\/ActivationFixture-[^/]+\.js$/, async (route) => {
      await released;
      await route.continue();
    });
    await page.reload();
    await waitForHydration(page);
    // In page coordinates: focusing or opening the field may scroll the page.
    const placement = () =>
      field.evaluate((element) => {
        const box = element.getBoundingClientRect();
        return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height };
      });
    const before = await placement();

    if (activation === "click") {
      await field.click();
    } else {
      await field.focus();
      await page.keyboard.press(activation);
    }
    release();

    await expect(list, activation).toBeVisible();
    await expect(field).toHaveAttribute("aria-expanded", "true");
    // Once: a replayed event that toggled twice would have closed it again.
    await page.waitForTimeout(REPLAY_SETTLE_MS);
    await expect(list, activation).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(list).toBeHidden();
    await expect(field).toBeFocused();
    await expect(field).toHaveText("First");
    // The server-rendered field and the hydrated one are the same size and place.
    expect(await placement(), activation).toEqual(before);
    await page.unrouteAll();
  }

  // Choosing an option reaches the island, and focus stays on the field.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(list).toBeHidden();
  await expect(field).toBeFocused();
  await expect(field).toHaveText("Second");
  await expect(page.getByTestId("activation-select")).toHaveText("chosen: second");
});

/** Too little room under the field for the open list. */
const ROOM_BELOW_PX = 12;

// Chromium only: the select places its list in script, alike in every engine.
// Showcases keep their lists below (styles/showcase-layout.css); this fixture does not.
test("a select with too little room below opens its list above the field, in place @fixture", async ({
  page,
}) => {
  await page.goto(FIXTURES);
  const field = page.getByRole("combobox", { name: "Choice" });
  const list = page.getByRole("listbox", { name: "Choice", includeHidden: true });
  const field_bottom = await field.evaluate((element) => element.getBoundingClientRect().bottom);
  await page.setViewportSize({ width: 1280, height: Math.ceil(field_bottom) + ROOM_BELOW_PX });
  await field.click();
  await expect(list).toBeVisible();
  await expect(list).toHaveAttribute("data-placement", "above");
  const [field_box, list_box] = await Promise.all([field.boundingBox(), list.boundingBox()]);
  if (field_box === null || list_box === null) throw new Error("The field or its list has no box.");
  expect(list_box.y + list_box.height).toBeLessThanOrEqual(field_box.y);
  expect(list_box.y).toBeGreaterThanOrEqual(0);
  // Opening scrolls the active option into view; above the field it is in view already.
  expect(await page.evaluate(() => scrollY)).toBe(0);
});
