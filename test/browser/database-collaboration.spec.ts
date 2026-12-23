import type { Locator, Page } from "@playwright/test";

import {
  COLLABORATION_WORKBOOK_COLUMNS,
  COLLABORATION_WORKBOOK_ROWS,
  makeCollaborationSnapshot,
} from "../../docs/src/showcases/collaboration-seed.js";
import { makeDatabaseSeedSnapshot } from "../../docs/src/showcases/database-seed.js";
import type { WorkbookSnapshot } from "../../packages/core/src/types.js";
import { expect, screenshotPixels, test } from "./fixtures.js";

// The two capability proof tabs: /showcases/collaboration/#database
// (IndexedDB persistence lifecycle) and /showcases/collaboration/ (two-client
// sequencing). Every test starts from an empty IndexedDB in a fresh context.

const READY_TIMEOUT = 30_000;
/** Covers the showcase's 6 s storm and 30 s drain window, plus remount time. */
const CHAOS_TIMEOUT = 50_000;
/** The database showcase's IndexedDB names (docs/src/showcases/DatabaseShowcase.tsx). */
const DOCUMENT_DATABASE = "sheetwrite-showcase-subscription-revenue";
const QUEUE_DATABASE = "sheetwrite-showcase-subscription-revenue-queue";
/** Newer than any queue schema version, so the showcase cannot open the queue. */
const FUTURE_QUEUE_VERSION = 1_000;
const FORECAST_ADJUSTMENT = 500;

/** One seed column by row, read from a showcase seed snapshot. */
function seed_column(snapshot: WorkbookSnapshot, sheet_id: string, col: number): unknown[] {
  const sheet = snapshot.sheets.find((candidate) => candidate.id === sheet_id);
  if (!sheet) throw new Error(`The seed has no ${sheet_id} sheet`);
  const values: unknown[] = [];
  for (const block of sheet.cells) {
    for (const cell of block.cells) {
      if (cell.colOffset === col && cell.value.kind === "literal") {
        values[block.startRow + cell.rowOffset] = cell.value.value;
      }
    }
  }
  return values;
}

/** Both pages show money totals as whole US dollars, e.g. "$92,814". */
const usd = (value: number): string => `$${value.toLocaleString("en-US")}`;
const ledger = makeDatabaseSeedSnapshot();
const seats = seed_column(ledger, "ledger", 1).map(Number);
const rates = seed_column(ledger, "ledger", 2).map(Number);
const DATABASE_SEED_TOTAL = usd(
  seats.reduce((total, count, row) => total + count * (rates[row] ?? 0), 0),
);
const plan = makeCollaborationSnapshot();
const COLLABORATION_SEED_VALUE = seed_column(plan, "plan", 2)
  .filter((amount): amount is number => typeof amount === "number")
  .reduce((total, amount) => total + amount, 0);
const COLLABORATION_SEED_TOTAL = usd(COLLABORATION_SEED_VALUE);
const ANA_ACCOUNT = String(seed_column(plan, "plan", 0)[0] ?? "the first row");

type DeletionOutcome = "deleted" | "blocked" | "failed";

/** Deletes one IndexedDB database; an open connection that ignores the request blocks it. */
function delete_database(page: Page, name: string): Promise<DeletionOutcome> {
  return page.evaluate(async (database_name) => {
    const { promise, resolve } = Promise.withResolvers<DeletionOutcome>();
    const request = indexedDB.deleteDatabase(database_name);
    request.onsuccess = () => resolve("deleted");
    request.onerror = () => resolve("failed");
    request.onblocked = () => resolve("blocked");
    return promise;
  }, name);
}

async function open_database(page: Page): Promise<void> {
  await page.goto("/showcases/collaboration/#database");
  await expect(page.getByTestId("dbx-status")).toHaveAttribute("data-status", "ready", {
    timeout: READY_TIMEOUT,
  });
}

async function open_collaboration(page: Page): Promise<void> {
  await page.goto("/showcases/collaboration/");
  await expect(page.getByTestId("clb-status")).toHaveAttribute("data-status", "ready", {
    timeout: READY_TIMEOUT,
  });
}

async function expect_both_clients(page: Page, version: string, total?: string): Promise<void> {
  await expect(page.getByTestId("clb-a-version")).toHaveText(version);
  await expect(page.getByTestId("clb-b-version")).toHaveText(version);
  const expected_total = total ?? (await page.getByTestId("clb-b-total").textContent()) ?? "";
  await expect(page.getByTestId("clb-a-total")).toHaveText(expected_total);
  await expect(page.getByTestId("clb-b-total")).toHaveText(expected_total);
}

/** The darkest channel a pixel of cell text reaches; gridlines and fills stay lighter. */
const TEXT_INK_MAX_CHANNEL = 128;

/**
 * What a collaborator's presence label in grid `grid_id` covers: cell text, or
 * the column headers. Their selection must start on the first row in view, so
 * the header band ends at its top.
 */
async function presence_label_cover(
  page: Page,
  grid_id: string,
  actor_id: string,
): Promise<{ headers: boolean; text: boolean }> {
  const grid = page.getByTestId(grid_id);
  const label = await grid.locator(`[data-sheetwrite-presence-label="${actor_id}"]`).boundingBox();
  const cells = await grid
    .locator(`[data-sheetwrite-presence="${actor_id}"]`)
    .first()
    .boundingBox();
  if (!label || !cells) throw new Error(`${actor_id} has no presence label or cells in view`);
  // The cells under the label, without the overlay that draws the label.
  const overlay = grid.locator(".sheetwrite-overlay");
  await overlay.evaluate((element: HTMLElement) => {
    element.style.visibility = "hidden";
  });
  const image = await page.screenshot({ clip: label });
  await overlay.evaluate((element: HTMLElement) => {
    element.style.visibility = "";
  });
  const pixels = await screenshotPixels(page, image);
  let text = false;
  for (let offset = 0; offset + 2 < pixels.length && !text; offset += 4) {
    text =
      Math.max(pixels[offset] ?? 0, pixels[offset + 1] ?? 0, pixels[offset + 2] ?? 0) <
      TEXT_INK_MAX_CHANNEL;
  }
  return { headers: label.y < cells.y, text };
}

function log_entry(page: Page, text: string): Locator {
  return page.getByTestId("dbx-log").locator("li", { hasText: text });
}

test.describe("database proof", () => {
  test("keeps durable pending work across a real page reload", async ({ page }) => {
    await open_database(page);
    await page.getByRole("switch", { name: "Autosave" }).uncheck();
    const commit = page.getByRole("button", { name: "Add one seat" });
    await commit.click();
    await commit.click();
    await expect(page.getByTestId("dbx-pending")).toHaveText("2");
    await expect(page.getByTestId("dbx-version")).toHaveText("0");
    // Durable puts are asynchronous; reload only once the queue is persisted.
    await expect(page.getByTestId("dbx-status")).toHaveAttribute("data-activity", "pending");

    await page.reload();
    await expect(page.getByTestId("dbx-status")).toHaveAttribute("data-status", "ready", {
      timeout: READY_TIMEOUT,
    });
    // Autosave defaults on after reload: the restored queue drains in order.
    await expect(page.getByTestId("dbx-pending")).toHaveText("0", { timeout: READY_TIMEOUT });
    await expect(page.getByTestId("dbx-version")).toHaveText("2");
    await expect(page.getByTestId("dbx-total")).not.toHaveText(DATABASE_SEED_TOTAL);
    // One mount restored the queue: a second StrictMode boot would restore it twice.
    await expect(log_entry(page, "Restored")).toHaveCount(1);
    const drained_total = (await page.getByTestId("dbx-total").textContent()) ?? "";

    // The in-page session restart reads the same data back from IndexedDB.
    await page.getByRole("button", { name: "Close and reopen session" }).click();
    await expect(page.getByTestId("dbx-status")).toHaveAttribute("data-status", "ready", {
      timeout: READY_TIMEOUT,
    });
    await expect(page.getByTestId("dbx-version")).toHaveText("2");
    await expect(page.getByTestId("dbx-total")).toHaveText(drained_total);

    // The page's own crash test does the same: three held edits, then a real reload.
    await page.getByTestId("dbx-crash").click();
    const report = page.getByTestId("dbx-crash-report");
    await expect(report).toHaveAttribute("data-state", "passed", { timeout: READY_TIMEOUT });
    await expect(report).toContainText("restored 3");
    await expect(page.getByTestId("dbx-pending")).toHaveText("0", { timeout: READY_TIMEOUT });
    await expect(page.getByTestId("dbx-version")).toHaveText("5");
    await expect(log_entry(page, "Restored")).toHaveCount(1);
  });

  test("an action holds the other controls from its click, so a second click is not lost", async ({
    page,
  }) => {
    await open_database(page);
    const reopen = page.getByRole("button", { name: "Close and reopen session" });
    const reload = page.getByTestId("dbx-crash");
    await expect(reload).toBeEnabled();

    // Read in the click's own task, before the action's code can run.
    const reload_enabled_after_click = await reopen.evaluate((button: HTMLButtonElement) => {
      button.click();
      return !document.querySelector<HTMLButtonElement>('[data-testid="dbx-crash"]')?.disabled;
    });
    expect(reload_enabled_after_click).toBe(false);
    await expect(log_entry(page, "Session closed and reopened")).toHaveCount(1);
    await expect(reload).toBeEnabled();
  });

  test("answers a lost acknowledgement idempotently and recovers from a conflict", async ({
    page,
  }) => {
    await open_database(page);
    await expect(page.getByTestId("dbx-diagnostics")).toHaveAttribute("open", "");
    const commit = page.getByRole("button", { name: "Add one seat" });

    // The server stores v1 but the acknowledgement never arrives. Autosave must
    // resend the durable record with its mutation id, and the retry must not
    // apply it twice.
    await page.getByRole("button", { name: "Lose next acknowledgement" }).click();
    await commit.click();
    await expect(page.getByTestId("dbx-pending")).toHaveText("0", { timeout: READY_TIMEOUT });
    await expect(page.getByTestId("dbx-version")).toHaveText("1");
    await expect(log_entry(page, "Duplicate acknowledgement")).toHaveCount(1);

    // An external writer advances the head; the next local commit rebases over
    // the missed tail and resubmits in place, without a remount.
    await page.getByRole("button", { name: "External writer commit" }).click();
    await expect(commit).toBeEnabled();
    // A remount replaces the Grid element inside the host.
    const mounted_grid = await page.getByTestId("dbx-grid").evaluateHandle((host) => {
      const grid = host.firstElementChild;
      if (!grid) throw new Error("The database Grid is not mounted");
      return grid;
    });
    await commit.click();
    // Recovery applies the missed v2 operation to the live Grid, and the
    // rebased commit is resubmitted once, as v3.
    await expect(
      log_entry(
        page,
        "Recovered at v2: applied 1 missed operation and resubmitted 1 rebased commit",
      ),
    ).toHaveCount(1, { timeout: READY_TIMEOUT });
    expect(await mounted_grid.evaluate((grid) => grid.isConnected)).toBe(true);
    await expect(page.getByTestId("dbx-version")).toHaveText("3");
    await expect(page.getByTestId("dbx-pending")).toHaveText("0");
    // Seed $92,814 + row 0 seat ($29) + row 1 seat ($49), with row 4's
    // 65 seats repriced from $49 to $1.70 by the external v2 writer.
    await expect(page.getByTestId("dbx-total")).toHaveText("$89,817.5");
    await expect(log_entry(page, "Recovered at v")).toHaveCount(1);
    await expect(log_entry(page, "Duplicate acknowledgement")).toHaveCount(1);
  });

  test.describe(() => {
    // The failed boot reports its version error to the console on purpose.
    test.use({ allowErrors: true });

    test("a failed boot closes the document database it opened", async ({ page }) => {
      // Hold the queue database at a newer version than the showcase opens, so
      // the session fails after the document database is already open.
      await page.goto("/docs/");
      await page.evaluate(
        async ({ name, version }) => {
          const { promise, resolve, reject } = Promise.withResolvers<void>();
          const request = indexedDB.open(name, version);
          request.onsuccess = () => {
            request.result.close();
            resolve();
          };
          request.onerror = () => reject(request.error);
          await promise;
        },
        { name: QUEUE_DATABASE, version: FUTURE_QUEUE_VERSION },
      );
      await page.goto("/showcases/collaboration/#database");
      await expect(page.getByTestId("dbx-status")).toHaveAttribute("data-status", "error", {
        timeout: READY_TIMEOUT,
      });
      expect(await delete_database(page, DOCUMENT_DATABASE)).toBe("deleted");
    });

    test("leaving the page while a session reopens leaves no session open", async ({ page }) => {
      await open_database(page);
      await page.getByRole("button", { name: "Close and reopen session" }).click();
      await page
        .getByRole("navigation", { name: "Site", exact: true })
        .getByRole("link", { name: "How to", exact: true })
        .click();
      await expect(page).toHaveURL(/\/docs\/features\/$/);
      // A boot that finished after unmount would keep its connection open and
      // block the deletion for good.
      await expect
        .poll(() => delete_database(page, DOCUMENT_DATABASE), { timeout: READY_TIMEOUT })
        .toBe("deleted");
    });
  });
});

test.describe("collaboration proof", () => {
  test("converges two clients with ordered commits and presence", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await open_collaboration(page);
    await expect_both_clients(page, "v0", COLLABORATION_SEED_TOTAL);
    // Ana starts on A1. At rest her name folds into a flag on her selection's
    // border: it covers neither A2's text nor the column headers.
    const label = page.locator(
      '[data-testid="clb-b-grid"] [data-sheetwrite-presence-label="actor-ana"]',
    );
    await expect
      .poll(() => presence_label_cover(page, "clb-b-grid", "actor-ana"), { timeout: 10_000 })
      .toEqual({ headers: false, text: false });
    await expect(label).toHaveAttribute("data-presence-kind", "flag");

    await page
      .locator('[data-client="a"]')
      .getByRole("button", { name: `Add $500 to ${ANA_ACCOUNT}` })
      .click();
    await expect_both_clients(page, "v1", usd(COLLABORATION_SEED_VALUE + FORECAST_ADJUSTMENT));
    await expect(page.getByTestId("clb-server-version")).toHaveText("v1");

    // Presence: the sample edit selected Ana's cell; Bram sees her.
    await expect(page.getByTestId("clb-b-roster")).toContainText("Ana");
    await expect(page.getByTestId("clb-a-roster")).toContainText("Bram");
    await expect(
      page.locator('[data-testid="clb-b-grid"] [data-sheetwrite-presence="actor-ana"]').first(),
    ).toBeVisible({ timeout: 10_000 });
    // Pointing at her cells shows her name in full, not cut to an ellipsis,
    // and still below the column headers. The grid comes out from under the
    // site's sticky header first.
    await page.getByTestId("clb-b-grid").evaluate((element) => {
      element.scrollIntoView({ block: "center" });
    });
    const cells = await page
      .locator('[data-testid="clb-b-grid"] [data-sheetwrite-presence="actor-ana"]')
      .first()
      .boundingBox();
    if (!cells) throw new Error("Ana's cells are not in view");
    await expect(label).toHaveAttribute("data-presence-kind", "flag");
    await page.mouse.move(cells.x + cells.width / 2, cells.y + cells.height / 2);
    await expect(label).toHaveAttribute("data-presence-kind", "chip");
    expect(await label.evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(
      true,
    );
    expect((await presence_label_cover(page, "clb-b-grid", "actor-ana")).headers).toBe(false);
  });

  test("converges after a storm of edits, disconnects, and reordered broadcasts", async ({
    page,
  }) => {
    test.setTimeout(CHAOS_TIMEOUT + READY_TIMEOUT);
    await open_collaboration(page);
    await page.getByTestId("clb-chaos").click();
    await expect(page.getByTestId("clb-chaos-report")).toHaveAttribute("data-phase", "converged", {
      timeout: CHAOS_TIMEOUT,
    });
    await expect(page.getByTestId("clb-chaos-report")).toContainText(
      `All ${COLLABORATION_WORKBOOK_ROWS * COLLABORATION_WORKBOOK_COLUMNS} cells match`,
    );
    // Both clients end on the server head with nothing queued.
    await expect_both_clients(
      page,
      (await page.getByTestId("clb-server-version").textContent()) ?? "",
    );
  });

  test("applies a multi-version restore as one atomic batch on the peer", async ({ page }) => {
    await open_collaboration(page);
    await page.getByTestId("clb-restore").click();
    const report = page.getByTestId("clb-batch-report");
    await expect(report).toHaveAttribute("data-state", "passed", { timeout: READY_TIMEOUT });
    await expect(report).toContainText("one atomic batch");
    await expect(report).toContainText("1 transaction");
    await expect(report).toContainText("525,000");
    // Both clients converge, and the untouched forecast keeps its total.
    await expect_both_clients(
      page,
      (await page.getByTestId("clb-server-version").textContent()) ?? "",
      COLLABORATION_SEED_TOTAL,
    );
  });

  test("buffers version gaps and recovers from a base-version conflict", async ({ page }) => {
    await open_collaboration(page);
    // The fault panels render open, beside their diagram.
    await expect(page.locator(".sw-clb__advanced")).toHaveAttribute("open", "");
    const hold_next = (slug: "a" | "b") =>
      page
        .locator(`[data-fault-client="${slug}"]`)
        .getByRole("button", { name: "Hold next broadcast" })
        .click();
    const ana_edit = page
      .locator('[data-client="a"]')
      .getByRole("button", { name: `Add $500 to ${ANA_ACCOUNT}` });

    // Gap: Bram's link holds v1 back, v2 arrives first and buffers.
    await hold_next("b");
    await ana_edit.click();
    await expect(page.getByTestId("clb-a-version")).toHaveText("v1");
    await ana_edit.click();
    await expect(page.getByTestId("clb-a-version")).toHaveText("v2");
    await expect(page.getByTestId("clb-b-version")).toHaveText("v0");
    await page
      .locator('[data-fault-client="b"]')
      .getByRole("button", { name: /Release held/ })
      .click();
    await expect_both_clients(page, "v2");

    // Conflict: Ana misses a server-authored commit and commits on a stale base.
    await hold_next("a");
    await page.getByRole("button", { name: "Server-authored commit" }).click();
    await expect(page.getByTestId("clb-b-version")).toHaveText("v3");
    await expect(page.getByTestId("clb-a-version")).toHaveText("v2");
    await ana_edit.click();
    // Ana's rebased edit lands on top of the server-authored commit at both clients.
    await expect_both_clients(page, "v4");
  });
});

test("a manual retry of a commit whose acknowledgement was lost applies it once", async ({
  page,
}) => {
  await open_database(page);
  await expect(page.getByTestId("dbx-diagnostics")).toHaveAttribute("open", "");
  // The server stores v1 but the client keeps the commit pending; the retry
  // with the same mutation id must not apply it twice.
  await page.getByRole("button", { name: "Lose next acknowledgement" }).click();
  await page.getByRole("button", { name: "Add one seat" }).click();
  await expect(page.getByTestId("dbx-pending")).toHaveText("1");
  await expect(page.getByTestId("dbx-version")).toHaveText("1");
  const committed_total = (await page.getByTestId("dbx-total").textContent()) ?? "";
  await page.getByRole("button", { name: "Retry pending commit" }).click();
  await expect(page.getByTestId("dbx-pending")).toHaveText("0");
  await expect(page.getByTestId("dbx-version")).toHaveText("1");
  await expect(page.getByTestId("dbx-total")).toHaveText(committed_total);
});

test("a range Bram selects shows in Ana's grid as his flag, as the Try it step says", async ({
  page,
}) => {
  await open_collaboration(page);
  await expect(page.getByText("Select a range in Bram's grid")).toBeVisible();
  const bram = page.getByTestId("clb-b-grid");
  await bram.evaluate((element) => element.scrollIntoView({ block: "center" }));
  const box = await bram.boundingBox();
  if (!box) throw new Error("Bram's grid is not in view");
  // Drag across a few cells below the headers.
  await page.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.4);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.6, box.y + box.height * 0.6, { steps: 4 });
  await page.mouse.up();
  const label = page.locator(
    '[data-testid="clb-a-grid"] [data-sheetwrite-presence-label="actor-bram"]',
  );
  await expect(
    page.locator('[data-testid="clb-a-grid"] [data-sheetwrite-presence="actor-bram"]').first(),
  ).toBeVisible({ timeout: 10_000 });
  // His name shows for a moment, then folds into the flag.
  await expect(label).toHaveAttribute("data-presence-kind", "flag", { timeout: 10_000 });
});
