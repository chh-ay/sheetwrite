// Captures the 0.8.0 surfaces in their interactive states, at each width and
// theme in one engine. Usage: node states.mjs <engine> <width> [flow…]
// `SWEEP_STATE_BROWSERS=N` runs the flows in N browsers at once (1 unset).
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import {
  THEMES,
  answer_in_time,
  image_path,
  is_touch,
  launch,
  next_frames,
  open_context,
  record,
  run_checks,
  watch_errors,
} from "./common.mjs";

const [engine, width, ...only] = process.argv.slice(2);
const touch = is_touch(width);

/** A checks-only pass (`SWEEP_CHECKS_ONLY=1`, as CI runs it) records the checks without images. */
const CHECKS_ONLY = process.env.SWEEP_CHECKS_ONLY === "1";
const READY_TIMEOUT_MS = 40_000;
const STEP_TIMEOUT_MS = 8_000;
const SETTLE_MS = 350;
/** How near the screen a showcase's grid host must come to start (near-viewport.ts). */
const SHOWCASE_PRELOAD_MARGIN_PX = 200;
/** Overlays a capture crops to and checks on their own, topmost first. */
const OVERLAYS = [
  "[role=alertdialog]:not([hidden])",
  "[role=dialog]:not([hidden])",
  "[role=menu]:not([hidden])",
  "[role=listbox]:not([hidden])",
  ".sheetwrite-panel",
  ".sheetwrite-notices:not([hidden])",
];

/** How much of a dialog's or a field's text the evidence of a failed step keeps. */
const EVIDENCE_TEXT_LENGTH = 200;
/** The reference each page's flow last went to through the Name Box. */
const named_cells = new WeakMap();

const first_line = (error) => error.message.split("\n")[0];

const press = (locator) => (touch ? locator.tap() : locator.click());

/** Presses the point at `locator`'s middle, for buttons the grid draws and hit-tests itself. */
async function press_box(page, locator, offset_y) {
  const box = await locator.boundingBox();
  if (!box) throw new Error("the target has no box");
  const x = box.x + box.width / 2;
  const y = offset_y === undefined ? box.y + box.height / 2 : box.y + offset_y;
  if (touch) await page.touchscreen.tap(x, y);
  else await page.mouse.click(x, y);
  await page.waitForTimeout(SETTLE_MS);
}

/**
 * Scrolls the page, then the sheet, until the floating object that holds
 * `locator` is wholly in the grid's object pane, or its top is when it is
 * taller: an anchor cell on screen can still leave a tall slicer under the
 * grid's lower edge.
 */
async function show_in_grid(page, locator) {
  await locator.scrollIntoViewIfNeeded();
  await locator.evaluate((element) => {
    const pane = element.closest(".sheetwrite-object-pane");
    const object = element.closest(".sheetwrite-object");
    const scroller = element.closest(".sheetwrite")?.querySelector(".sheetwrite-scroller");
    if (!pane || !object || !scroller) throw new Error("the target is not a grid object");
    const view = pane.getBoundingClientRect();
    const box = object.getBoundingClientRect();
    const overhang = Math.min(box.bottom - view.bottom, box.top - view.top);
    if (overhang > 0) scroller.scrollTop += overhang;
    // A grid narrower than the object's reach cuts it at the right edge.
    const overhang_right = Math.min(box.right - view.right, box.left - view.left);
    if (overhang_right > 0) scroller.scrollLeft += overhang_right;
  });
  await page.waitForTimeout(SETTLE_MS);
  await locator.scrollIntoViewIfNeeded();
}

async function open_showcase(page, path, ready) {
  await page.goto(path);
  // On a narrow screen the steps show one at a time, so the ready step may
  // wait behind the pager: present is enough.
  await page
    .getByRole("button", { name: ready, includeHidden: true })
    .first()
    .waitFor({ state: "attached", timeout: READY_TIMEOUT_MS });
  // A showcase starts its grid once the grid's host comes within 200 px of the
  // screen (docs/src/showcases/lib/near-viewport.ts). On a short phone the
  // host starts lower than that, so scroll it up to the screen's foot, as a
  // reader would; a host already near the screen stays where it is.
  await page.evaluate((margin) => {
    const host = document.querySelector(".sw-showcase__grid");
    const top = host?.getBoundingClientRect().top ?? 0;
    if (top > innerHeight + margin) scrollBy(0, top - innerHeight);
  }, SHOWCASE_PRELOAD_MARGIN_PX);
  await page.locator(".sheetwrite canvas").first().waitFor({ timeout: READY_TIMEOUT_MS });
  await page.waitForTimeout(SETTLE_MS);
}

async function name_box(page, reference) {
  named_cells.set(page, reference);
  const box = page.getByRole("combobox", { name: "Cell reference" }).first();
  await box.fill(reference);
  await box.press("Enter");
  await next_frames(page);
}

function ribbon(page) {
  return page.getByRole("region", { name: "Ribbon" }).first();
}

/** Selects a ribbon tab, through More tabs where the strip folds it away. */
async function ribbon_tab(page, name) {
  // A step may have scrolled the page; the ribbon must be on screen to press it.
  await ribbon(page).scrollIntoViewIfNeeded();
  const tab = ribbon(page).getByRole("tab", { name, exact: true });
  if (await tab.isVisible()) {
    if ((await tab.getAttribute("aria-selected")) !== "true") await press(tab);
    return;
  }
  await press(ribbon(page).getByRole("button", { name: "More tabs" }));
  await press(page.getByRole("menuitem", { name, exact: true }));
}

/**
 * Presses a ribbon command by name. A narrow ribbon folds groups into a
 * More groups popup or a group button; `group` names the group to open then.
 */
async function ribbon_button(page, name, group) {
  const shown = () => page.getByRole("button", { name, exact: true }).locator("visible=true");
  if ((await shown().count()) === 0) {
    const more = ribbon(page).getByRole("button", { name: "More groups" });
    if (await more.isVisible()) await press(more);
    else if (group) await press(ribbon(page).getByRole("button", { name: group, exact: true }));
  }
  if ((await shown().count()) === 0 && group) {
    const folded = page.getByRole("button", { name: group, exact: true }).locator("visible=true");
    if (await folded.count()) await press(folded.first());
  }
  const before = await shown().count();
  await press(shown().first());
  await page.waitForTimeout(SETTLE_MS);
  // A folded group named as its only button (PivotTable Styles at 768)
  // opens a popup that holds the button itself.
  if ((await shown().count()) > before) {
    await press(shown().last());
    await page.waitForTimeout(SETTLE_MS);
  }
}

async function menu_item(page, name) {
  const item = page
    .locator("[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=option]")
    .filter({ hasText: name })
    .locator("visible=true")
    .first();
  if (touch) await item.tap();
  else await item.hover().then(() => item.click());
  await page.waitForTimeout(SETTLE_MS);
}

async function escape(page, times = 1) {
  for (let count = 0; count < times; count++) await page.keyboard.press("Escape");
  await page.waitForTimeout(150);
}

/**
 * A showcase draws its canvas before its scenario is ready, and publishes its
 * grid on the window only then: wait for the grid, not the canvas.
 */
async function spreadsheet_grid_eval(page, body, argument) {
  await page.waitForFunction(() => window.__sheetwriteSpreadsheetGrid !== undefined, null, {
    timeout: READY_TIMEOUT_MS,
  });
  return page.evaluate(
    ([source, value]) => {
      const grid = window.__sheetwriteSpreadsheetGrid;
      if (!grid) throw new Error("the spreadsheet showcase has not published its grid");
      return new Function("grid", "value", source)(grid, value);
    },
    [body, argument],
  );
}

async function analysis_grid_eval(page, body, argument) {
  await page.waitForFunction(() => window.__sheetwriteAnalysisGrid !== undefined, null, {
    timeout: READY_TIMEOUT_MS,
  });
  return page.evaluate(
    ([source, value]) => {
      const grid = window.__sheetwriteAnalysisGrid;
      if (!grid) throw new Error("the analysis showcase has not published its grid");
      return new Function("grid", "value", source)(grid, value);
    },
    [body, argument],
  );
}

/** The topmost open overlay, for the detail crop and its own checks. */
async function topmost_overlay(page) {
  for (const selector of OVERLAYS) {
    const overlays = page.locator(selector).locator("visible=true");
    const count = await overlays.count();
    if (count === 0) continue;
    const handle = overlays.nth(count - 1);
    const box = await handle.boundingBox();
    if (box && box.width > 8 && box.height > 8) return { selector, box };
  }
  return null;
}

/**
 * The focus, the open overlays, the cell editor and each published grid's active cell and the cell
 * the flow went to: they tell whether the input arrived, and what came of it.
 */
async function page_evidence(page) {
  return page.evaluate(
    ({ named_cell, overlay_selector, text_length }) => {
      const describe = (element) =>
        element && {
          element: element.tagName.toLowerCase(),
          class: element.getAttribute("class"),
          role: element.getAttribute("role"),
          label: element.getAttribute("aria-label"),
          text: (element.value ?? element.textContent ?? "").slice(0, text_length),
        };
      const cell_evidence = (grid, address) =>
        address && {
          row: address.row + 1,
          column: address.col + 1,
          input: grid.getCellInput(address.row, address.col)?.text ?? null,
          text: grid.getCellText(address),
        };
      const [, letters, row_number] = /^([A-Z]+)(\d+)/.exec(named_cell ?? "") ?? [];
      const letters_in_alphabet = 26;
      const code_before_a = "A".charCodeAt(0) - 1;
      const column_number = [...(letters ?? "")].reduce(
        (column, letter) => column * letters_in_alphabet + letter.charCodeAt(0) - code_before_a,
        0,
      );
      const grid_evidence = (grid) => {
        const sheet = grid.getActiveSheet();
        const named_address = row_number && {
          sheet,
          row: Number(row_number) - 1,
          col: column_number - 1,
        };
        return {
          mode: grid.getCellMode(),
          active_cell: cell_evidence(grid, grid.getActiveSheetCell()),
          named_cell: cell_evidence(grid, named_address || null),
          circular_reference: grid.getCircularReference(),
        };
      };
      const published_grids = Object.keys(window)
        .filter((name) => name.startsWith("__sheetwrite"))
        .map((name) => [name, window[name]?.grid ?? window[name]])
        .filter(([, grid]) => typeof grid?.getActiveSheetCell === "function");

      return {
        window_has_focus: document.hasFocus(),
        focus: describe(document.activeElement),
        editor: describe(document.querySelector(".sheetwrite-editor")),
        overlays: [...document.querySelectorAll(overlay_selector)].map((overlay) => ({
          ...describe(overlay),
          is_visible: overlay.checkVisibility(),
        })),
        grids: Object.fromEntries(
          published_grids.map(([name, grid]) => [name, grid_evidence(grid)]),
        ),
      };
    },
    {
      named_cell: named_cells.get(page),
      overlay_selector: OVERLAYS.join(","),
      text_length: EVIDENCE_TEXT_LENGTH,
    },
  );
}

/** What the page shows at a step that failed or wasn't reached, with a picture of the window. */
async function failure_evidence(page, { theme, surface, state }) {
  const image = image_path("states", surface, `${state}.failed`, theme, width, engine, "png");
  const shown = await answer_in_time(page_evidence(page)).catch((error) => ({
    unreadable: first_line(error),
  }));
  const failure_image = await page.screenshot({ path: image }).then(
    () => image,
    (error) => `no picture: ${first_line(error)}`,
  );
  return { shown, failure_image };
}

async function capture(context_info, page, surface, state, expect_visible) {
  const { theme, errors } = context_info;
  const entry = { phase: "states", surface, state, theme, width: Number(width), engine };
  try {
    await page.waitForTimeout(SETTLE_MS);
    await answer_in_time(next_frames(page));
    if (expect_visible) {
      entry.reached = await expect_visible().then(
        () => true,
        (error) => {
          entry.reach_error = first_line(error);
          return false;
        },
      );
    } else entry.reached = true;
    if (!entry.reached) {
      Object.assign(entry, await failure_evidence(page, { theme, surface, state }));
    }
    entry.theme_applied = await answer_in_time(
      page.evaluate(() => document.documentElement.dataset.theme),
    );
    entry.findings = await answer_in_time(run_checks(page, { touch, theme }));
    if (CHECKS_ONLY) {
      entry.status = "ok";
      entry.errors = errors.take();
      record("states", entry);
      return;
    }
    const image = image_path("states", surface, state, theme, width, engine, "png");
    await page.screenshot({ path: image });
    entry.image = image;
    const overlay = await topmost_overlay(page);
    const viewport = page.viewportSize();
    const clip = overlay && {
      x: Math.max(0, overlay.box.x - 8),
      y: Math.max(0, overlay.box.y - 8),
      right: Math.min(viewport.width, overlay.box.x + overlay.box.width + 8),
      bottom: Math.min(viewport.height, overlay.box.y + overlay.box.height + 8),
    };
    if (clip && clip.right - clip.x > 8 && clip.bottom - clip.y > 8) {
      const detail = image.replace(/\.png$/, ".detail.png");
      await page.screenshot({
        path: detail,
        clip: { x: clip.x, y: clip.y, width: clip.right - clip.x, height: clip.bottom - clip.y },
      });
      entry.detail = detail;
      entry.overlay = overlay.selector;
    }
    entry.status = "ok";
  } catch (error) {
    entry.status = "failed";
    entry.error = first_line(error);
  }
  entry.errors = errors.take();
  record("states", entry);
}

/** Runs one flow's steps; a step that fails is recorded and ends the flow. */
async function flow(context_info, page, surface, steps) {
  for (const [state, action, expect_visible] of steps) {
    try {
      await action();
    } catch (error) {
      const { theme, errors } = context_info;
      record("states", {
        phase: "states",
        surface,
        state,
        theme,
        width: Number(width),
        engine,
        status: "failed",
        error: first_line(error),
        ...(await failure_evidence(page, { theme, surface, state })),
        errors: errors.take(),
      });
      return;
    }
    await capture(context_info, page, surface, state, expect_visible);
  }
}

/** A 160 by 100 scene, a sun over hills, which the pictures flow inserts through the file picker. */
const PICTURE_FILE = {
  name: "scene.png",
  mimeType: "image/png",
  buffer: readFileSync(fileURLToPath(new URL("fixtures/scene.png", import.meta.url))),
};
const PICTURE_SIZE = { width: 160, height: 100 };
/** Popups keep this far from the window's edges (POPUP_VIEWPORT_MARGIN in core). */
const POPUP_MARGIN = 8;

/**
 * An inserted picture shows its image at its own aspect ratio: at its
 * natural size, or scaled down whole to fit the visible cells, as Excel
 * inserts one.
 */
async function picture_drawn(picture) {
  const drawn = await picture.evaluate((frame) => {
    const image = frame.querySelector("img");
    const box = frame.getBoundingClientRect();
    return {
      loaded: image instanceof HTMLImageElement && image.complete && image.naturalWidth > 0,
      width: box.width,
      height: box.height,
    };
  });
  if (!drawn.loaded) throw new Error("the picture shows no image");
  const ratio = PICTURE_SIZE.width / PICTURE_SIZE.height;
  // A pixel of rounding either way, on each side.
  if (Math.abs(drawn.width - drawn.height * ratio) > 2 || drawn.width > PICTURE_SIZE.width + 1) {
    throw new Error(`the picture is drawn ${drawn.width}×${drawn.height}, not at 16:10`);
  }
}

/**
 * The picture's menu keeps the window's margin and opens with no row
 * focused; on touch it is the action bar, beside the picture, not over it.
 */
async function picture_menu_placed(page, picture, shown_menu) {
  await shown_menu.waitFor({ timeout: STEP_TIMEOUT_MS });
  await next_frames(page);
  const box = await shown_menu.boundingBox();
  const frame = await picture.boundingBox();
  const viewport = page.viewportSize();
  if (!box || !frame || !viewport) throw new Error("the picture's menu has no box");
  const room = {
    left: box.x,
    top: box.y,
    right: viewport.width - box.x - box.width,
    bottom: viewport.height - box.y - box.height,
  };
  const tight = Object.entries(room).filter(([, gap]) => gap < POPUP_MARGIN - 0.5);
  if (tight.length) {
    throw new Error(`the picture's menu is within ${POPUP_MARGIN} px of the ${tight[0][0]} edge`);
  }
  const chosen = await page.evaluate(
    () =>
      document.activeElement?.matches(".sheetwrite-row:focus, .sheetwrite-row:focus-visible") ??
      false,
  );
  if (chosen) throw new Error("the picture's menu opens with a row focused");
  if (!touch) return;
  const covers =
    box.x < frame.x + frame.width &&
    frame.x < box.x + box.width &&
    box.y < frame.y + frame.height &&
    frame.y < box.y + box.height;
  if (covers) throw new Error("the picture's touch menu covers the picture");
}

const SPREADSHEET = ["/showcases/spreadsheet/", "Narrow"];
const ANALYSIS = ["/showcases/analysis/", "Go to the order"];
const dialog = (page, name) => () =>
  page.getByRole("dialog", { name }).first().waitFor({ timeout: STEP_TIMEOUT_MS });
const menu = (page) => () =>
  page.locator("[role=menu]").locator("visible=true").first().waitFor({ timeout: STEP_TIMEOUT_MS });

/** Three outcome notices and a running task, as `grid.notify` and `grid.progress` show them. */
const NOTICES_AND_PROGRESS = `
  grid.notify({ message: "Pasted 120 cells.", kind: "success", action: { label: "Undo", run() {} }, duration: 0 });
  grid.notify({
    message: "3 cells were not pasted: they break the column's validation rule.",
    kind: "warning",
    action: { label: "Show them", run() {} },
    duration: 0,
  });
  grid.notify({
    message: "Export failed: the network connection was lost.",
    kind: "error",
    action: { label: "Try again", run() {} },
    duration: 0,
  });
  grid.progress({ message: "Importing Sales.xlsx", value: 0.45, cancel() {} });
`;

const FLOWS = {
  /** The site's own overlays: the menu (where the header has one) and search. */
  async site(info, page) {
    await page.goto("/docs/start/first-grid/");
    const menu = page.locator("button[aria-controls=sw-docs-navigation]").locator("visible=true");
    const dialog = page.locator(".sw-nav-dialog[open]");
    const steps = [];
    if ((await menu.count()) > 0)
      steps.push(
        [
          "menu",
          () => press(menu.first()),
          // The drawer is in place once its slide has ended.
          () =>
            dialog.evaluate((element) =>
              Promise.all(element.getAnimations().map((animation) => animation.finished)),
            ),
        ],
        ["menu-closed", () => escape(page), () => dialog.waitFor({ state: "detached" })],
      );
    steps.push([
      "search",
      async () => {
        await press(page.locator(".sw-search-button").locator("visible=true").first());
        await page.keyboard.type("sum");
      },
      () => page.locator(".sw-search-results a").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
    ]);
    await flow(info, page, "site", steps);
  },
  async notices(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await flow(info, page, "notices", [
      [
        "stack-and-status-bar",
        async () => {
          await spreadsheet_grid_eval(page, NOTICES_AND_PROGRESS);
          // The status bar, where the task shows, is at the bottom of the spreadsheet.
          await page.locator(".sheetwrite-progress").first().scrollIntoViewIfNeeded();
        },
        () => page.locator(".sheetwrite-progress").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
    // A grid without the shell shows its running task as a pill over the cells.
    await page.goto("/showcases/formatting/");
    // The grid starts when it nears the viewport, below the fold on a phone.
    // Bring its host on screen and keep it there: scrolling on past it while
    // the browser holds frames back (a WebKit that has just launched) passes
    // the host before its observer ever sees it, and the grid never starts.
    await page.locator(".sw-showcase__grid").first().scrollIntoViewIfNeeded();
    await page.waitForFunction(() => window.__sheetwriteFormattingGrid !== undefined, null, {
      timeout: READY_TIMEOUT_MS,
    });
    await page.locator(".sheetwrite canvas").first().scrollIntoViewIfNeeded();
    await page.waitForTimeout(SETTLE_MS);
    await flow(info, page, "notices", [
      [
        "stack-and-pill",
        () =>
          page.evaluate((source) => {
            new Function("grid", source)(window.__sheetwriteFormattingGrid);
          }, NOTICES_AND_PROGRESS),
        () =>
          page.locator(".sheetwrite-progress-pill").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },
  /** Excel's circular-reference warning after an edit closes a loop, then the status bar naming it. */
  async "circular-reference"(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await name_box(page, "M2");
    await flow(info, page, "circular-reference", [
      [
        "warning",
        async () => {
          await page.keyboard.type("=M2+1");
          await page.keyboard.press("Enter");
        },
        () =>
          page
            .getByRole("alertdialog", { name: "Circular Reference Warning" })
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "status-bar",
        async () => {
          await press(page.getByRole("alertdialog").getByRole("button", { name: "OK" }));
          // The status bar is at the bottom of the spreadsheet.
          await page.locator(".sheetwrite-shell-status").first().scrollIntoViewIfNeeded();
        },
        () =>
          page
            .locator(".sheetwrite-shell-status", { hasText: "Circular References: M2" })
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        // The active sheet tab keeps a long name whole ahead of the status.
        "status-bar-long-sheet-name",
        () =>
          spreadsheet_grid_eval(
            page,
            `grid.renameSheet(grid.getActiveSheet(), "Quarterly sales by region");`,
          ),
        () =>
          page
            .getByRole("tab", { name: /Quarterly sales by region/ })
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },
  async "conditional-formatting"(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await name_box(page, "E2:G40");
    await flow(info, page, "conditional-formatting", [
      [
        "menu",
        () =>
          ribbon_tab(page, "Home").then(() =>
            ribbon_button(page, "Conditional Formatting", "Styles"),
          ),
        menu(page),
      ],
      ["highlight-submenu", () => menu_item(page, "Highlight Cells Rules"), menu(page)],
      ["greater-than-empty", () => menu_item(page, "Greater Than"), dialog(page, "Greater Than")],
      [
        "greater-than-live-preview",
        async () => {
          await page
            .getByRole("dialog", { name: "Greater Than" })
            .getByRole("textbox")
            .first()
            .fill("15");
        },
        dialog(page, "Greater Than"),
      ],
      [
        "greater-than-applied",
        async () => {
          await press(
            page.getByRole("dialog", { name: "Greater Than" }).getByRole("button", { name: "OK" }),
          );
        },
      ],
      [
        "data-bars-gallery",
        async () => {
          await ribbon_button(page, "Conditional Formatting", "Styles");
          await menu_item(page, "Data Bars");
        },
        menu(page),
      ],
      [
        "data-bars-applied",
        async () => {
          await press(page.getByRole("menuitem", { name: /Blue/ }).locator("visible=true").first());
        },
      ],
      [
        "color-scales-gallery",
        async () => {
          await name_box(page, "F2:F40");
          await ribbon_button(page, "Conditional Formatting", "Styles");
          await menu_item(page, "Color Scales");
        },
        menu(page),
      ],
      [
        "color-scales-applied",
        async () => {
          await press(
            page
              .getByRole("menuitem", { name: /Green - Yellow - Red/ })
              .locator("visible=true")
              .first(),
          );
        },
      ],
      [
        "icon-sets-gallery",
        async () => {
          await name_box(page, "E2:E40");
          await ribbon_button(page, "Conditional Formatting", "Styles");
          await menu_item(page, "Icon Sets");
        },
        menu(page),
      ],
      [
        "icon-sets-applied",
        async () => {
          await press(page.locator("[role=menu] [role=menuitem]").locator("visible=true").nth(2));
          await name_box(page, "A1");
        },
      ],
      [
        "rules-manager",
        async () => {
          await name_box(page, "C2:G40");
          await ribbon_button(page, "Conditional Formatting", "Styles");
          if ((await page.locator("[role=menu]").locator("visible=true").count()) === 0)
            await ribbon_button(page, "Conditional Formatting", "Styles");
          await menu_item(page, "Manage Rules…");
        },
        dialog(page, "Conditional Formatting Rules Manager"),
      ],
      [
        "new-rule",
        async () => {
          await press(
            page
              .getByRole("dialog", { name: "Conditional Formatting Rules Manager" })
              .getByRole("button", { name: "New Rule…" }),
          );
        },
        () => page.getByRole("dialog").nth(1).waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async tables(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await name_box(page, "A1:G20");
    await flow(info, page, "tables", [
      [
        "format-as-table-gallery",
        () => ribbon_tab(page, "Home").then(() => ribbon_button(page, "Format as Table", "Styles")),
        menu(page),
      ],
      [
        "create-table-dialog",
        async () => {
          await press(
            page
              .locator("[role=menu] :is([role=menuitem], [role=menuitemradio], [role=option])")
              .locator("visible=true")
              .nth(9),
          );
        },
        dialog(page, "Create Table"),
      ],
      [
        "table-created",
        async () => {
          await press(
            page.getByRole("dialog", { name: "Create Table" }).getByRole("button", { name: "OK" }),
          );
          await name_box(page, "B3");
        },
      ],
      ["table-design-tab", () => ribbon_tab(page, "Table Design")],
      [
        "table-styles-gallery",
        () => ribbon_button(page, "Quick Styles", "Table Styles"),
        menu(page),
      ],
      [
        "table-filter-dropdown",
        async () => {
          // A phone's gallery is a sheet with its own Back level.
          await escape(page, 2);
          // Escape reaches the grid, which keeps the focus on a touch screen,
          // so More groups stays open over the grid; its button closes it.
          const more = ribbon(page).getByRole("button", { name: "More groups" });
          if ((await more.count()) > 0 && (await more.getAttribute("aria-expanded")) === "true")
            await press(more);
          const button = page.locator(".sheetwrite-autofilter-button").nth(1);
          await button.scrollIntoViewIfNeeded();
          await press_box(page, button);
        },
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async charts(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    const chart = page.locator("[data-chart-id]").first();
    const elements = page.getByRole("dialog", { name: "Chart Elements" });
    await flow(info, page, "charts", [
      [
        "inserted",
        async () => {
          await name_box(page, "A1:A12,E1:E12,G1:G12");
          await ribbon_tab(page, "Insert");
          await ribbon_button(page, "Chart", "Charts");
          await chart.waitFor({ timeout: STEP_TIMEOUT_MS });
        },
      ],
      [
        "chart-elements",
        () => press(chart.getByRole("button", { name: "Chart Elements" })),
        () => elements.waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "data-labels-on",
        async () => {
          await press(elements.getByRole("checkbox", { name: "Data Labels" }));
        },
      ],
      [
        "chart-design-tab",
        async () => {
          await escape(page);
          await ribbon_tab(page, "Chart Design");
        },
      ],
      ["change-colors", () => ribbon_button(page, "Change Colors", "Chart Styles"), menu(page)],
      [
        "quick-layout",
        async () => {
          await escape(page);
          await ribbon_button(page, "Quick Layout", "Chart Layouts");
        },
        menu(page),
      ],
      [
        "add-chart-element",
        async () => {
          await escape(page);
          await ribbon_button(page, "Add Chart Element", "Chart Layouts");
        },
        menu(page),
      ],
      [
        "format-pane",
        async () => {
          await escape(page);
          await press(chart.getByRole("button", { name: "Chart Elements" }));
          await press(elements.getByRole("button", { name: "More Options…" }));
        },
        () =>
          page
            .locator(".sheetwrite-panel")
            .getByRole("heading", { name: "Format Chart Area" })
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "format-axis",
        async () => {
          const pane = page.locator(".sheetwrite-panel");
          await press(pane.getByRole("combobox", { name: "Element" }));
          await press(page.getByRole("option", { name: "Vertical (Value) Axis" }));
        },
        () =>
          page
            .locator(".sheetwrite-panel")
            .getByRole("heading", { name: "Format Axis" })
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async pictures(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    const picture = page.locator(".sheetwrite-object[data-picture-id]").first();
    const shown_menu = page.locator(".sheetwrite-context-menu").locator("visible=true").first();
    await flow(info, page, "pictures", [
      [
        "inserted",
        async () => {
          // A cell every width shows, so the picture lands in view.
          await name_box(page, "B3");
          await ribbon_tab(page, "Insert");
          const chooser = page.waitForEvent("filechooser", { timeout: STEP_TIMEOUT_MS });
          await ribbon_button(page, "Pictures", "Illustrations");
          await (await chooser).setFiles(PICTURE_FILE);
          await picture.waitFor({ timeout: STEP_TIMEOUT_MS });
          await picture.scrollIntoViewIfNeeded();
        },
        () => picture_drawn(picture),
      ],
      [
        "picture-menu",
        async () => {
          const box = await picture.boundingBox();
          if (!box) throw new Error("the picture has no box");
          const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
          // A tap on the selected picture opens its menu on touch, as a right-click does.
          if (touch) await page.touchscreen.tap(x, y);
          else await page.mouse.click(x, y, { button: "right" });
        },
        () => picture_menu_placed(page, picture, shown_menu),
      ],
      [
        "alt-text",
        async () => {
          // The touch bar moves what the phone's width cannot hold into More.
          const command = page.getByRole("menuitem", { name: "Edit Alt Text…" });
          if (!(await command.locator("visible=true").count())) {
            await press(shown_menu.getByRole("menuitem", { name: "More" }));
          }
          await menu_item(page, "Edit Alt Text…");
        },
        dialog(page, "Alt Text"),
      ],
      ...(touch
        ? []
        : [
            [
              "picture-menu-keyboard",
              async () => {
                await escape(page);
                await picture.focus();
                await page.keyboard.press("Shift+F10");
              },
              async () => {
                await shown_menu.waitFor({ timeout: STEP_TIMEOUT_MS });
                // The keyboard's menu starts on its first row, with the focus ring.
                const row = await page.evaluate(
                  () => document.activeElement?.matches(".sheetwrite-row:focus-visible") ?? false,
                );
                if (!row) throw new Error("the keyboard's menu has no focused first row");
              },
            ],
          ]),
    ]);
  },

  async alignment(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await name_box(page, "B2:D6");
    await flow(info, page, "alignment", [
      [
        "orientation-menu",
        () => ribbon_tab(page, "Home").then(() => ribbon_button(page, "Orientation", "Alignment")),
        menu(page),
      ],
      [
        "rotated-wrapped",
        async () => {
          await escape(page);
          await spreadsheet_grid_eval(
            page,
            "grid.actions.setTextRotation(45); grid.actions.toggleWrap(); grid.actions.setVerticalAlign('middle'); grid.actions.setAlign('center');",
          );
        },
      ],
      [
        "format-cells-alignment",
        async () => {
          await spreadsheet_grid_eval(page, "grid.actions.formatCells();");
          const tab = page
            .getByRole("dialog", { name: "Format Cells" })
            .getByRole("tab", { name: "Alignment" });
          await press(tab);
        },
        dialog(page, "Format Cells"),
      ],
      [
        "format-cells-alignment-dropdown",
        () =>
          press(
            page
              .getByRole("dialog", { name: "Format Cells" })
              .locator(".sheetwrite-select")
              .locator("visible=true")
              .first(),
          ),
        () =>
          page
            .locator(".sheetwrite-dropdown")
            .locator("visible=true")
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async "context-menu"(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await flow(info, page, "context-menu", [
      [
        "cell",
        async () => {
          const scroller = page.locator(".sheetwrite-scroller").first();
          await scroller.scrollIntoViewIfNeeded();
          const box = await scroller.boundingBox();
          if (!box) throw new Error("the grid has no box");
          await page.mouse.click(box.x + box.width * 0.3, box.y + box.height * 0.3, {
            button: "right",
          });
        },
        () =>
          page
            .locator(".sheetwrite-context-menu")
            .locator("visible=true")
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async "date-picker"(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    // A date, a 24-hour date and time, and a 12-hour time, in the last
    // column, which the name box scrolls to the screen's right edge on a phone.
    await spreadsheet_grid_eval(
      page,
      `const sheet = grid.getActiveSheet();
      const set = (row, value, numberFormat) => ({
        op: "set",
        addr: { sheet, row, col: 6 },
        value: { kind: "literal", value },
        style: { numberFormat },
      });
      grid.applyTransaction({ patches: [
        set(1, 46349, "d mmm yyyy"),
        set(2, 46349.375, "yyyy-mm-dd hh:mm"),
        set(3, 0.4375, "h:mm:ss AM/PM"),
      ] });`,
    );
    const picker = () =>
      page
        .getByRole("dialog", { name: /^Choose (date|time)$/ })
        .waitFor({ timeout: STEP_TIMEOUT_MS });
    const edit = async (reference) => {
      await escape(page);
      await name_box(page, reference);
      await page.keyboard.press("F2");
    };
    await flow(info, page, "date-picker", [
      ["date", () => edit("G2"), picker],
      ["date-calendar-focused", () => page.keyboard.press("Alt+ArrowDown"), picker],
      ["datetime-24-hour", () => edit("G3"), picker],
      ["time-12-hour", () => edit("G4"), picker],
    ]);
  },

  async "right-to-left"(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await flow(info, page, "right-to-left", [
      [
        "sheet-rtl",
        async () => {
          await ribbon_tab(page, "Page Layout");
          await ribbon_button(page, "Sheet Right-to-Left", "Sheet Options");
          await name_box(page, "C4");
        },
      ],
    ]);
  },

  async split(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await flow(info, page, "split", [
      [
        "split-at-e12",
        async () => {
          await name_box(page, "E12");
          await ribbon_tab(page, "View");
          await ribbon_button(page, "Split", "Window");
        },
      ],
    ]);
  },

  async zoom(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await flow(info, page, "zoom", [
      [
        "zoom-in-ribbon",
        async () => {
          await ribbon_tab(page, "View");
          await ribbon_button(page, "Zoom In", "Zoom");
          await ribbon_button(page, "Zoom In", "Zoom");
        },
      ],
      ["zoom-175", () => spreadsheet_grid_eval(page, "grid.setZoom(1.75);")],
      ["zoom-50", () => spreadsheet_grid_eval(page, "grid.setZoom(0.5);")],
    ]);
  },

  async keytips(info, page) {
    if (touch) return;
    await open_showcase(page, ...SPREADSHEET);
    await page.locator(".sheetwrite").first().focus();
    const badge = () =>
      page.locator(".sheetwrite-key-tip").first().waitFor({ timeout: STEP_TIMEOUT_MS });
    await flow(info, page, "keytips", [
      ["tabs", () => page.keyboard.press("Alt"), badge],
      ["home", () => page.keyboard.press("h"), badge],
      [
        "insert",
        async () => {
          await page.keyboard.press("Escape");
          await page.keyboard.press("n");
        },
        badge,
      ],
    ]);
  },

  async "touch-dialogs"(info, page) {
    await open_showcase(page, ...SPREADSHEET);
    await name_box(page, "A1:G20");
    await flow(info, page, "touch-dialogs", [
      [
        "sort",
        () => spreadsheet_grid_eval(page, "grid.actions.customSort();"),
        dialog(page, "Sort"),
      ],
      [
        "data-validation",
        async () => {
          await escape(page);
          await name_box(page, "C3");
          await spreadsheet_grid_eval(page, "grid.actions.dataValidation();");
        },
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "format-cells-fill",
        async () => {
          await escape(page);
          await spreadsheet_grid_eval(page, "grid.actions.formatCells();");
          await press(
            page.getByRole("dialog", { name: "Format Cells" }).getByRole("tab", { name: "Fill" }),
          );
        },
        dialog(page, "Format Cells"),
      ],
      [
        "format-cells-border",
        async () => {
          await press(
            page.getByRole("dialog", { name: "Format Cells" }).getByRole("tab", { name: "Border" }),
          );
        },
        dialog(page, "Format Cells"),
      ],
      [
        "insert-cells",
        async () => {
          await escape(page);
          await spreadsheet_grid_eval(page, "grid.actions.insertCells({ ask: true });");
        },
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async pivots(info, page) {
    await open_showcase(page, ...ANALYSIS);
    await press(page.getByRole("tab", { name: "Summary sheet", exact: true }));
    const first_value = await analysis_grid_eval(
      page,
      `
      const pivot = grid.getPivots("summary")[0];
      const result = pivot ? grid.getPivotResult("summary", pivot.id) : null;
      if (!result || result.status !== "ok") throw new Error("no pivot output");
      const col = result.anchor.col + result.labelCols;
      const row = result.anchor.row + result.headerRows;
      let letters = "";
      for (let n = col + 1; n > 0; n = Math.floor((n - 1) / 26)) letters = String.fromCharCode(65 + ((n - 1) % 26)) + letters;
      return { reference: letters + (row + 1), row, col, label: String.fromCharCode(65 + result.anchor.col) + (row + 1) };
    `,
    );
    const select_value = () => name_box(page, first_value.reference);
    await flow(info, page, "pivots", [
      [
        "analyze-tab",
        async () => {
          await select_value();
          await ribbon_tab(page, "PivotTable Analyze");
        },
      ],
      ["field-list-toggled-off", () => ribbon_button(page, "Field List", "Show")],
      [
        "field-settings",
        async () => {
          await escape(page);
          await select_value();
          await ribbon_tab(page, "PivotTable Analyze");
          await ribbon_button(page, "Field Settings", "Active Field");
        },
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "options-dialog",
        async () => {
          await escape(page);
          await ribbon_button(page, "Options", "PivotTable");
        },
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "fields-items-sets",
        async () => {
          await escape(page);
          await ribbon_button(page, "Fields, Items, & Sets", "Calculations");
        },
        menu(page),
      ],
      [
        "calculated-field",
        () => menu_item(page, "Calculated Field"),
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "design-tab",
        async () => {
          await escape(page);
          await select_value();
          await ribbon_tab(page, "Design");
        },
      ],
      ["report-layout", () => ribbon_button(page, "Report Layout", "Layout"), menu(page)],
      [
        "pivot-styles",
        async () => {
          await escape(page);
          await ribbon_button(page, "PivotTable Styles", "PivotTable Styles");
        },
        menu(page),
      ],
      [
        "expand-buttons",
        async () => {
          await escape(page);
          await analysis_grid_eval(
            page,
            `
          const pivot = grid.getPivots("summary")[0];
          grid.setPivot({ ...pivot, rows: [...pivot.columns, ...pivot.rows], columns: [] }, "summary");
        `,
          );
          await name_box(page, "A1");
        },
        () =>
          page
            .locator(".sheetwrite-pivot-expand-button")
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "collapsed-item",
        async () => {
          const box = await page.locator(".sheetwrite-pivot-expand-button").first().boundingBox();
          if (!box) throw new Error("the +/- button has no box");
          if (touch) await page.touchscreen.tap(box.x + box.width / 2, box.y + box.height / 2);
          else await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
        },
      ],
      [
        "row-label-filter",
        async () => {
          await press_box(page, page.locator(".sheetwrite-autofilter-button").first());
        },
        () => page.getByRole("dialog").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  async slicers(info, page) {
    await open_showcase(page, ...ANALYSIS);
    await press(page.getByRole("tab", { name: "Summary sheet", exact: true }));
    const anchor = await analysis_grid_eval(
      page,
      `
      const slicer = grid.getSlicers("summary").find((candidate) => candidate.kind === "slicer");
      if (!slicer) throw new Error("the Summary sheet has no slicer");
      return String.fromCharCode(65 + slicer.anchor.col) + (slicer.anchor.row + 1);
    `,
    );
    const items = page.locator(".sheetwrite-slicer .sheetwrite-slicer-item");
    await flow(info, page, "slicers", [
      [
        "slicer-and-timeline",
        async () => {
          await name_box(page, anchor);
          await items.first().waitFor({ timeout: STEP_TIMEOUT_MS });
        },
      ],
      [
        "slicer-filtered",
        async () => {
          // A narrow grid stacks the slicer under the pivot, below the anchor cell.
          await show_in_grid(page, items.first());
          await press(items.first());
        },
      ],
      [
        "slicer-tab",
        async () => {
          await press(
            page
              .locator(
                ".sheetwrite-slicer:not(:has(.sheetwrite-timeline)) .sheetwrite-slicer-header",
              )
              .first(),
          );
          await ribbon_tab(page, "Slicer");
        },
      ],
      [
        "timeline-tab",
        async () => {
          const timeline = page.locator(".sheetwrite-timeline").first();
          await show_in_grid(page, timeline);
          await press_box(page, timeline, 8);
          await ribbon_tab(page, "Timeline");
        },
      ],
      [
        "insert-slicer-panel",
        async () => {
          await name_box(page, "B6");
          await ribbon_tab(page, "Insert");
          await ribbon_button(page, "Slicer", "Filters");
        },
        () => page.locator(".sheetwrite-panel").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "insert-timeline-panel",
        async () => {
          await escape(page);
          await name_box(page, "B6");
          await ribbon_tab(page, "Insert");
          await ribbon_button(page, "Timeline", "Filters");
        },
        () => page.locator(".sheetwrite-panel").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },

  // The panels and dialogs that hold a list, each with more rows than fit, so
  // a list that squeezes its rows instead of scrolling shows in the checks.
  async lists(info, page) {
    /** More names than the Name Manager shows without scrolling. */
    const NAME_COUNT = 24;
    /** Copies of one rule: with it, more than the Rules Manager's list holds. */
    const RULE_COPIES = 9;
    /** A press this far into a rule's row lands on its first line, not on a field. */
    const ROW_PRESS_INSET_PX = 4;
    await open_showcase(page, ...SPREADSHEET);
    await page.waitForFunction(() => window.__sheetwriteSpreadsheetGrid !== undefined, null, {
      timeout: READY_TIMEOUT_MS,
    });
    await spreadsheet_grid_eval(
      page,
      `
      grid.applyTransaction({
        patches: Array.from({ length: value }, (_, index) => ({
          op: "setNamedRange",
          namedRange: { name: "Name_" + (index + 1), formula: "=Sales!$G$2:$G$" + (index + 3) },
        })),
      });
    `,
      NAME_COUNT,
    );
    const panel = () =>
      page
        .locator(".sheetwrite-panel")
        .locator("visible=true")
        .first()
        .waitFor({ timeout: STEP_TIMEOUT_MS });
    const close_panel = async () => {
      const close = page
        .locator(".sheetwrite-panel")
        .locator("visible=true")
        .getByRole("button", { name: /^Close/ });
      if (await close.count()) await press(close.first());
    };
    await flow(info, page, "lists", [
      [
        "name-manager",
        async () => {
          await ribbon_tab(page, "Formulas");
          await ribbon_button(page, "Name Manager", "Defined Names");
        },
        panel,
      ],
      [
        "name-manager-selected",
        () =>
          press(
            page
              .locator(".sheetwrite-panel")
              .getByRole("button", { name: /^Edit Name_2 / })
              .first(),
          ),
        panel,
      ],
      [
        "data-model",
        async () => {
          await close_panel();
          await ribbon_tab(page, "Data");
          await ribbon_button(page, "Data Model", "Data Tools");
        },
        panel,
      ],
      [
        "find-all",
        async () => {
          await close_panel();
          await spreadsheet_grid_eval(page, "grid.actions.find();");
          const find = page.locator(".sheetwrite-find").locator("visible=true").first();
          await find.locator(".sheetwrite-find-input").fill("e");
          await press(find.getByRole("button", { name: "Find All" }));
        },
        () => page.locator(".sheetwrite-find-result").first().waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "formula-help",
        async () => {
          await escape(page, 2);
          await name_box(page, "K2");
          await page.keyboard.type("=S");
        },
        () =>
          page
            .locator("[role=listbox]")
            .locator("visible=true")
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "formula-help-arguments",
        () => page.keyboard.type("UMIFS("),
        () =>
          page
            .locator(".sheetwrite-formula-help")
            .locator("visible=true")
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
      [
        "custom-lists",
        async () => {
          await escape(page, 2);
          await name_box(page, "A1:H40");
          await spreadsheet_grid_eval(page, "grid.actions.customSort();");
          await press(
            page
              .getByRole("dialog", { name: "Sort" })
              .getByRole("combobox", { name: /Order/ })
              .first(),
          );
          await press(page.getByRole("option", { name: /Custom List/ }).first());
        },
        dialog(page, "Custom Lists"),
      ],
      [
        "format-cells-font",
        async () => {
          await escape(page, 2);
          await spreadsheet_grid_eval(page, "grid.actions.formatCells();");
          await press(
            page.getByRole("dialog", { name: "Format Cells" }).getByRole("tab", { name: "Font" }),
          );
        },
        dialog(page, "Format Cells"),
      ],
      [
        "shortcuts",
        async () => {
          await escape(page);
          await spreadsheet_grid_eval(page, "grid.openKeyboardSettings();");
        },
        dialog(page, /Keyboard shortcuts/),
      ],
      [
        "rules-manager-many",
        async () => {
          await escape(page);
          await name_box(page, "E2:E40");
          await ribbon_tab(page, "Home");
          await ribbon_button(page, "Conditional Formatting", "Styles");
          await menu_item(page, "Data Bars");
          await press(page.getByRole("menuitem", { name: /Blue/ }).locator("visible=true").first());
          await ribbon_button(page, "Conditional Formatting", "Styles");
          if ((await page.locator("[role=menu]").locator("visible=true").count()) === 0)
            await ribbon_button(page, "Conditional Formatting", "Styles");
          await menu_item(page, "Manage Rules…");
          const manager = page.getByRole("dialog", {
            name: "Conditional Formatting Rules Manager",
          });
          const row = manager.getByRole("row").nth(1);
          const box = await row.boundingBox();
          if (!box) throw new Error("the Rules Manager lists no rule");
          const x = box.x + ROW_PRESS_INSET_PX;
          const y = box.y + ROW_PRESS_INSET_PX;
          if (touch) await page.touchscreen.tap(x, y);
          else await page.mouse.click(x, y);
          for (let copy = 0; copy < RULE_COPIES; copy++)
            await press(manager.getByRole("button", { name: "Duplicate Rule" }));
        },
        dialog(page, "Conditional Formatting Rules Manager"),
      ],
      [
        "new-rule",
        () =>
          press(
            page
              .getByRole("dialog", { name: "Conditional Formatting Rules Manager" })
              .getByRole("button", { name: "New Rule…" }),
          ),
        dialog(page, "New Formatting Rule"),
      ],
      [
        "pivot-fields",
        async () => {
          await open_showcase(page, ...ANALYSIS);
          await press(page.getByRole("tab", { name: "Summary sheet", exact: true }));
          await analysis_grid_eval(
            page,
            `
            grid.setSelection({ kind: "cell", addr: { sheet: "summary", row: 2, col: 1 } });
            grid.actions.showPivotFields();
          `,
          );
        },
        () =>
          page
            .locator(".sheetwrite-panel-field-item")
            .first()
            .waitFor({ timeout: STEP_TIMEOUT_MS }),
      ],
    ]);
  },
};

/** Runs one flow in one theme in a context of its own. */
async function run_flow(browser, theme, name) {
  const context = await open_context(browser, width, theme);
  const page = await context.newPage();
  page.setDefaultTimeout(STEP_TIMEOUT_MS);
  const errors = watch_errors(page);
  try {
    await FLOWS[name]({ theme, errors }, page);
  } catch (error) {
    record("states", {
      phase: "states",
      surface: name,
      state: "setup",
      theme,
      width: Number(width),
      engine,
      status: "failed",
      error: first_line(error),
      ...(await failure_evidence(page, { theme, surface: name, state: "setup" })),
      errors: errors.take(),
    });
  }
  await context.close();
}

const selected = only.length ? only : Object.keys(FLOWS);
const pending = THEMES.flatMap((theme) => selected.map((name) => ({ theme, name })));
// Each browser takes the next flow when it finishes one, so a long flow does
// not hold up the others. A browser of its own keeps a flow's focus and input
// apart from the flows beside it.
const browser_count = Math.min(Number(process.env.SWEEP_STATE_BROWSERS ?? 1), pending.length);
await Promise.all(
  Array.from({ length: browser_count }, async () => {
    const browser = await launch(engine);
    for (let next = pending.shift(); next; next = pending.shift()) {
      await run_flow(browser, next.theme, next.name);
    }
    await browser.close();
  }),
);
