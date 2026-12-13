import type { Page } from "@playwright/test";

import { expect, nextFrames, test } from "./fixtures.js";

// An icon never stands alone: every ribbon button that shows an icon shows its
// label too. A group that no longer fits with its labels collapses into one
// labelled button (the group's icon and name), as Excel's ribbon does, rather
// than shrinking to bare icons. Excel's own icon rows stay as Excel draws them:
// the dense Font, Alignment and Number rows, and the zoom box's − and +. No
// label is ever cut: groups that still do not fit fold into one "More" button.

/**
 * Selects each ribbon tab the row shows and lists the visible buttons with an
 * icon and no visible text, except the rows Excel draws as icons, every label
 * cut by its button, the ribbon's scrolling rows or the page edge, and every
 * two labels whose lines overlap, as Excel's never do.
 */
function label_problems_on_every_tab(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const ribbon = document.querySelector(".sheetwrite-ribbon");
    if (ribbon === null) return ["no ribbon"];
    const frames = () =>
      new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const shown = (element: Element) => {
      const box = element.getBoundingClientRect();
      return box.width > 2 && box.height > 2 && getComputedStyle(element).visibility !== "hidden";
    };
    const hidden = (element: Element | null, button: Element) => {
      for (
        let node = element;
        node !== null && node !== button.parentElement;
        node = node.parentElement
      ) {
        const style = getComputedStyle(node);
        if (style.display === "none" || style.clipPath === "inset(50%)") return true;
      }
      return false;
    };
    const has_text = (button: Element) => {
      const walker = document.createTreeWalker(button, NodeFilter.SHOW_TEXT);
      for (let text = walker.nextNode(); text !== null; text = walker.nextNode()) {
        if ((text.textContent ?? "").trim() === "") continue;
        const range = document.createRange();
        range.selectNodeContents(text);
        if (range.getBoundingClientRect().width > 2 && !hidden(text.parentElement, button)) {
          return true;
        }
      }
      return false;
    };
    // A label is cut when its text box or its chevron leaves its button, an
    // ancestor that clips (a scrolling row), or the page; or when its own
    // text overflows.
    const cut = (button: Element) => {
      const page = document.documentElement;
      const edges: DOMRect[] = [new DOMRect(0, 0, page.clientWidth, page.clientHeight)];
      for (let node: Element | null = button; node !== null; node = node.parentElement) {
        if (node === button || getComputedStyle(node).overflowX !== "visible") {
          edges.push(node.getBoundingClientRect());
        }
        if (node === ribbon) break;
      }
      const outside = (box: DOMRect) =>
        edges.some(
          (edge) =>
            box.left < edge.left - 1 ||
            box.right > edge.right + 1 ||
            box.top < edge.top - 1 ||
            box.bottom > edge.bottom + 1,
        );
      const walker = document.createTreeWalker(button, NodeFilter.SHOW_TEXT);
      for (let text = walker.nextNode(); text !== null; text = walker.nextNode()) {
        if ((text.textContent ?? "").trim() === "") continue;
        const parent = text.parentElement;
        if (parent === null || hidden(parent, button)) continue;
        const range = document.createRange();
        range.selectNodeContents(text);
        const box = range.getBoundingClientRect();
        if (box.width <= 2) continue;
        if (parent.scrollWidth > parent.clientWidth + 1) return text.textContent ?? "";
        // A label box shorter than its line clips the glyphs' tops and tails.
        if (
          getComputedStyle(parent).overflowY !== "visible" &&
          parent.scrollHeight > parent.clientHeight + 1
        ) {
          return text.textContent ?? "";
        }
        if (outside(box)) return text.textContent ?? "";
      }
      for (const chevron of button.querySelectorAll(":scope > .sheetwrite-chevron")) {
        if (shown(chevron) && outside(chevron.getBoundingClientRect())) return "▾";
      }
      return undefined;
    };
    const found: string[] = [];
    const tabs = [...ribbon.querySelectorAll<HTMLElement>(".sheetwrite-ribbon-tabs [role=tab]")];
    for (const tab of tabs) {
      if (!shown(tab)) continue;
      tab.click();
      await frames();
      for (const button of ribbon.querySelectorAll("button")) {
        if (!shown(button)) continue;
        const group = button.closest(".sheetwrite-ribbon-group")?.getAttribute("aria-label");
        const name = button.getAttribute("aria-label") ?? button.title;
        const where = `${tab.textContent ?? ""}: ${group ?? "tab row"} › ${name}`;
        const clipped = cut(button);
        if (clipped !== undefined) found.push(`${where} label "${clipped.trim()}" is cut`);
        const icon = button.querySelector("svg, .sheetwrite-icon");
        if (icon === null || !shown(icon) || has_text(button)) continue;
        if (button.closest(".sheetwrite-ribbon-row") !== null) continue;
        if (button.closest('.sheetwrite-ribbon-group[aria-label="Zoom"]') !== null) continue;
        // A large split button's face is its icon: the arrow half under it shows the label.
        const arrow = button.parentElement?.querySelector(
          ":scope > .sheetwrite-ribbon-split-arrow",
        );
        if (arrow != null && arrow !== button && has_text(arrow)) continue;
        found.push(`${where} shows an icon without its label`);
      }
      // A group's caption and a checkbox's label are cut the same way.
      for (const label of ribbon.querySelectorAll(
        ".sheetwrite-ribbon-group-label, .sheetwrite-ribbon-check",
      )) {
        if (!shown(label) || hidden(label, label)) continue;
        const clipped = cut(label);
        if (clipped !== undefined) {
          found.push(`${tab.textContent ?? ""}: label "${clipped.trim()}" is cut`);
        }
      }
      // Every shown line of text and every chevron, with the button, caption
      // or tab it belongs to.
      const lines: { owner: Element; text: string; box: DOMRect }[] = [];
      const walker = document.createTreeWalker(ribbon, NodeFilter.SHOW_TEXT);
      for (let text = walker.nextNode(); text !== null; text = walker.nextNode()) {
        const parent = text.parentElement;
        if (parent === null || (text.textContent ?? "").trim() === "") continue;
        const owner = parent.closest("button, .sheetwrite-ribbon-group-label") ?? parent;
        if (hidden(parent, owner)) continue;
        const range = document.createRange();
        range.selectNodeContents(text);
        for (const box of range.getClientRects()) {
          if (box.width > 2 && box.height > 2) {
            lines.push({ owner, text: (text.textContent ?? "").trim(), box });
          }
        }
      }
      for (const chevron of ribbon.querySelectorAll(".sheetwrite-chevron")) {
        const owner = chevron.closest("button") ?? chevron;
        if (!shown(chevron) || hidden(chevron, owner)) continue;
        const name = owner.getAttribute("aria-label") ?? "";
        lines.push({ owner, text: `${name} ▾`, box: chevron.getBoundingClientRect() });
      }
      for (const [index, line] of lines.entries()) {
        for (const other of lines.slice(index + 1)) {
          if (other.owner === line.owner) continue;
          const across =
            Math.min(line.box.right, other.box.right) - Math.max(line.box.left, other.box.left);
          const down =
            Math.min(line.box.bottom, other.box.bottom) - Math.max(line.box.top, other.box.top);
          if (across > 0.5 && down > 0.5) {
            found.push(`${tab.textContent ?? ""}: "${line.text}" overlaps "${other.text}"`);
          }
        }
      }
    }
    return found;
  });
}

test("every ribbon button shows its whole label, on any tab, 1440 px to 320 px", async ({
  page,
}) => {
  test.setTimeout(240_000);
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  const problems = new Set<string>();

  for (const side_panel of [false, true]) {
    if (side_panel) {
      await page.setViewportSize({ width: 1_440, height: 900 });
      await page.getByRole("tab", { name: "Formulas" }).click();
      await page.getByRole("button", { name: "Name Manager" }).first().click();
      await expect(page.locator(".sheetwrite-panel-host:not([hidden])")).toBeVisible();
    }
    for (let width = 1_440; width >= 320; width -= 20) {
      await page.setViewportSize({ width, height: 900 });
      await nextFrames(page);
      // The page's try steps above the ribbon wrap as it narrows; measure the
      // ribbon where a visitor sees it, not below the window's foot.
      await page.locator(".sheetwrite-ribbon").scrollIntoViewIfNeeded();
      for (const problem of await label_problems_on_every_tab(page)) {
        problems.add(`${side_panel ? "with" : "without"} panel at ${width} px, ${problem}`);
      }
    }
  }
  expect([...problems]).toEqual([]);
});

test("in a table, the contextual Table Design tab and its commands show whole labels, 1440 px to 320 px", async ({
  page,
}) => {
  test.setTimeout(240_000);
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  const name_box = page.getByRole("textbox", { name: "Cell reference" });
  await name_box.fill("B2");
  await name_box.press("Enter");
  await page.getByRole("tab", { name: "Insert" }).click();
  await page.getByRole("button", { name: "Table", exact: true }).click();
  await page
    .getByRole("dialog", { name: "Create Table" })
    .getByRole("button", { name: "OK" })
    .click();
  await expect(page.getByRole("tab", { name: "Table Design" })).toBeVisible();

  const problems = new Set<string>();
  for (let width = 1_440; width >= 320; width -= 20) {
    await page.setViewportSize({ width, height: 900 });
    await nextFrames(page);
    for (const problem of await label_problems_on_every_tab(page)) {
      problems.add(`at ${width} px, ${problem}`);
    }
  }
  expect([...problems]).toEqual([]);
});

// Excel's large buttons put a label of several words on two lines, broken at
// a space, and grow to fit a long word; a dropdown's chevron ends the second
// line. Between them the three workbooks show every tab: File (spreadsheet),
// every Data Tools command, Relationships included (data model), and Review
// (version history).
test("no ribbon label overlaps another or leaves its button, full and compact, 1920 px to 1280 px", async ({
  page,
}) => {
  test.setTimeout(120_000);
  const problems = new Set<string>();

  for (const [showcase, ready] of [
    ["spreadsheet", () => expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled()],
    [
      "data-model",
      () =>
        expect(
          page.getByTestId("model-relationship-orders-products").getByText("Keys match"),
        ).toBeVisible({ timeout: 30_000 }),
    ],
    [
      "version-history",
      () =>
        expect(
          page
            .getByRole("complementary", { name: "Controls" })
            .getByText("Budget approved", { exact: true }),
        ).toBeVisible({ timeout: 30_000 }),
    ],
  ] as const) {
    await page.setViewportSize({ width: 1_920, height: 900 });
    await page.goto(`/showcases/${showcase}/`);
    await ready();
    const mode = page.locator(".sheetwrite-ribbon-mode");
    for (const compact of [false, true]) {
      if ((await mode.getAttribute("aria-pressed")) !== String(compact)) await mode.click();
      await expect(page.locator(".sheetwrite-ribbon")).toHaveAttribute(
        "data-mode",
        compact ? "compact" : "full",
      );
      for (const width of [1_920, 1_440, 1_280]) {
        await page.setViewportSize({ width, height: 900 });
        await nextFrames(page);
        // The window's foot is not a label's edge: measure the ribbon in view.
        await page.locator(".sheetwrite-ribbon").scrollIntoViewIfNeeded();
        for (const problem of await label_problems_on_every_tab(page)) {
          problems.add(`${showcase}, ${compact ? "compact" : "full"} at ${width} px, ${problem}`);
        }
      }
    }
  }
  expect([...problems]).toEqual([]);
});

test("in a pivot, the contextual PivotTable Analyze and Design tabs and their commands show whole labels, 1440 px to 320 px", async ({
  page,
}) => {
  test.setTimeout(240_000);
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/analysis/");
  await expect(page.getByRole("button", { name: "Go to the order" })).toBeEnabled({
    timeout: 30_000,
  });
  // The showcase opens on Summary, whose pivot starts at A1.
  const name_box = page.getByRole("textbox", { name: "Cell reference" });
  await name_box.fill("B3");
  await name_box.press("Enter");
  await expect(page.getByRole("tab", { name: "PivotTable Analyze" })).toBeVisible();
  await expect(page.getByRole("tab", { name: "Design", exact: true })).toBeVisible();

  const problems = new Set<string>();
  for (let width = 1_440; width >= 320; width -= 20) {
    await page.setViewportSize({ width, height: 900 });
    await nextFrames(page);
    for (const problem of await label_problems_on_every_tab(page)) {
      problems.add(`at ${width} px, ${problem}`);
    }
  }
  expect([...problems]).toEqual([]);

  // Leaving the pivot hides both tabs, as Excel does.
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.getByRole("tab", { name: "Orders sheet" }).click();
  await expect(page.getByRole("tab", { name: "PivotTable Analyze" })).toBeHidden();
});

test("a collapsed group is one labelled button that opens its labelled commands", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1_440, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await page.getByRole("tab", { name: "Formulas" }).click();
  await page.getByRole("button", { name: "Name Manager" }).first().click();
  await page.getByRole("tab", { name: "Data" }).click();
  await page.setViewportSize({ width: 1_000, height: 900 });
  const group = page.locator('.sheetwrite-ribbon-group[aria-label="Show/Hide"]');
  await expect(group).toHaveAttribute("data-size", "collapsed");
  const button = group.locator(".sheetwrite-ribbon-group-button");
  await expect(button).toHaveAccessibleName("Show/Hide");
  await expect(button).toContainText("Show/Hide");
  await expect(button).toHaveAttribute("aria-haspopup", "true");

  // Keyboard: Enter opens it, and its commands show their labels.
  await button.focus();
  await page.keyboard.press("Enter");
  await expect(button).toHaveAttribute("aria-expanded", "true");
  for (const name of ["Hide Rows", "Unhide Rows", "Hide Columns", "Unhide Columns"]) {
    await expect(page.getByRole("button", { name, exact: true })).toContainText(name);
  }
  // One column in the command model's order, inside the page's visible area
  // (scrollbar left out).
  const layout = await page.evaluate(() => {
    const boxes = ["Hide Rows", "Unhide Rows", "Hide Columns", "Unhide Columns"].map((name) =>
      [...document.querySelectorAll(".sheetwrite-ribbon-popup button")]
        .find((button) => button.textContent === name)
        ?.getBoundingClientRect(),
    );
    if (boxes.some((box) => box === undefined)) return "missing";
    const [first, ...rest] = boxes as DOMRect[];
    if (rest.some((box, index) => box.left !== first?.left || box.top <= (boxes[index]?.top ?? 0)))
      return "not one column in order";
    const right = Math.max(...boxes.map((box) => box?.right ?? 0));
    return right <= document.documentElement.clientWidth ? "ok" : "outside the page";
  });
  expect(layout).toBe("ok");
  await page.keyboard.press("Escape");
  await expect(button).toHaveAttribute("aria-expanded", "false");
});

test("running a command from a collapsed group's dropdown closes it", async ({ page }) => {
  await page.setViewportSize({ width: 834, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await page.getByRole("tab", { name: "Data" }).click();
  const popups = page.locator(".sheetwrite-ribbon-popup");
  const sort_group = page.locator(
    '.sheetwrite-ribbon-group[aria-label="Sort & Filter"] .sheetwrite-ribbon-group-button',
  );

  // Pointer: Custom Sort opens the Sort dialog, and the dropdown is gone.
  await sort_group.click();
  await expect(sort_group).toHaveAttribute("aria-expanded", "true");
  await page.getByRole("button", { name: "Custom Sort" }).first().click();
  const sort_dialog = page.getByRole("dialog", { name: "Sort" });
  await expect(sort_dialog).toBeVisible();
  await expect(popups).toHaveCount(0);
  await expect(sort_group).toHaveAttribute("aria-expanded", "false");
  await sort_dialog.getByRole("button", { name: "Cancel" }).click();

  // Keyboard: the dropdown closes, and focus goes where the command leaves it,
  // here the grid, not into the ribbon or nowhere.
  await page.setViewportSize({ width: 1_000, height: 900 });
  const show_hide = page.locator(
    '.sheetwrite-ribbon-group[aria-label="Show/Hide"] .sheetwrite-ribbon-group-button',
  );
  // At 834 px Show/Hide is folded into More, so its button is not shown. The
  // ribbon re-fits on the frame after the resize; until then there is nothing
  // to focus. Act once the re-fit shows Show/Hide as its own button again.
  await expect(show_hide).toBeVisible();
  await show_hide.focus();
  await page.keyboard.press("Enter");
  await expect(show_hide).toHaveAttribute("aria-expanded", "true");
  await page.keyboard.press("Enter");
  await expect(popups).toHaveCount(0);
  const focus = await page.evaluate(() => {
    const active = document.activeElement;
    if (active === null || active === document.body) return "nowhere";
    return active.closest(".sheetwrite-ribbon") === null ? "outside the ribbon" : "in the ribbon";
  });
  expect(focus).toBe("outside the ribbon");
});

/** Each ribbon group's name and size, in order, and whether it is folded into More. */
function group_sizes(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    [...document.querySelectorAll(".sheetwrite-ribbon-group")].map(
      (group) =>
        `${group.getAttribute("aria-label")}: ${group.getAttribute("data-size")}` +
        (group.hasAttribute("data-overflow") ? " in More" : ""),
    ),
  );
}

/** The groups as a fit at the page's width lays them out: a resize away and back fits afresh. */
async function fresh_fit(page: Page, width: number): Promise<string[]> {
  await page.setViewportSize({ width: width - 1, height: 900 });
  await nextFrames(page);
  await page.setViewportSize({ width, height: 900 });
  await nextFrames(page);
  return group_sizes(page);
}

const WIDER_LABELS = ".sheetwrite-ribbon-group .sheetwrite-label { letter-spacing: 0.3em; }";

test("the ribbon fits again when its labels change width at the same width, as a late stylesheet or font makes them", async ({
  page,
}) => {
  // A dev server injects stylesheets after the first fit, and a web font can
  // arrive after it; neither changes the ribbon's width.
  const width = 1_440;
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await nextFrames(page);
  const before = await group_sizes(page);

  const wider_labels = await page.addStyleTag({ content: WIDER_LABELS });
  await nextFrames(page);
  const after_wider = await group_sizes(page);
  expect(after_wider).not.toEqual(before);
  expect(after_wider).toEqual(await fresh_fit(page, width));

  await wider_labels.evaluate((style) => style.parentNode?.removeChild(style));
  await nextFrames(page);
  expect(await group_sizes(page)).toEqual(before);
});

test("a label width change while More is open fits the ribbon once More closes", async ({
  page,
}) => {
  // At this width the Data tab folds Show/Hide into More.
  const width = 834;
  await page.setViewportSize({ width, height: 900 });
  await page.goto("/showcases/spreadsheet/");
  await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
  await page.getByRole("tab", { name: "Data" }).click();
  const more = page.getByRole("button", { name: "More groups" });
  await expect(more).toBeVisible();
  const before = await group_sizes(page);

  // A fit would close More, so the ribbon keeps its layout while More is open.
  // More opens from the keyboard: a click scrolls the button into view, and a
  // popup closes on a scroll once its button has moved, which the wider labels
  // do, so that scroll event, if it came after them, would close More first.
  await more.focus();
  await nextFrames(page);
  await page.keyboard.press("Enter");
  await expect(more).toHaveAttribute("aria-expanded", "true");
  await page.addStyleTag({ content: WIDER_LABELS });
  await nextFrames(page);
  await expect(more).toHaveAttribute("aria-expanded", "true");

  await page.keyboard.press("Escape");
  await expect(more).toHaveAttribute("aria-expanded", "false");
  await nextFrames(page);
  const after_close = await group_sizes(page);
  expect(after_close).not.toEqual(before);
  expect(after_close).toEqual(await fresh_fit(page, width));
});

test.describe("on a touch screen", () => {
  test.use({ hasTouch: true });

  test("a tap opens a collapsed group @portability", async ({ page }) => {
    await page.setViewportSize({ width: 1_000, height: 900 });
    await page.goto("/showcases/spreadsheet/");
    await expect(page.getByRole("button", { name: "Narrow" })).toBeEnabled();
    await page.getByRole("tab", { name: "Data" }).tap();
    const button = page.locator(
      '.sheetwrite-ribbon-group[aria-label="Show/Hide"] .sheetwrite-ribbon-group-button',
    );
    await expect(button).toBeVisible();
    await button.tap();
    await expect(button).toHaveAttribute("aria-expanded", "true");
    await expect(page.getByRole("button", { name: "Hide Rows", exact: true })).toContainText(
      "Hide Rows",
    );
  });
});
