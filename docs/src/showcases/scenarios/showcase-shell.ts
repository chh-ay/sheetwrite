import type { Grid, GridOptions, SheetwriteAddon } from "@sheetwrite/core";
import { dashboardsAddon } from "@sheetwrite/core/dashboards";
import { pivotsAddon } from "@sheetwrite/core/pivots";
import { createSpreadsheetShell, type SpreadsheetShell } from "@sheetwrite/core/shell";

import { observeSiteTheme } from "../../lib/site-theme.js";
import { whenStylesReady } from "../../lib/styles-ready.js";
import { frameOnStart } from "../lib/first-view.js";
import { shareLiveWorkbook } from "../lib/live-workbook.js";
import { siteGridTheme } from "../site-grid-theme.js";

/** A spreadsheet shell with the site's theme, as the feature showcases mount it. */
export interface ShowcaseShell {
  readonly grid: Grid;
  readonly element: HTMLElement;
  dispose(): void;
}

/**
 * Mount the spreadsheet shell (ribbon, name box, formula bar, sheet tabs) in
 * `host` with the dashboards and pivots add-ons and `addons`, in the site's
 * colours, following the site theme, and share its grid as the page's live
 * workbook for the Download .xlsx section. Resolves `null` when `signal`
 * aborted first; create nothing then.
 */
export async function mountShowcaseShell(
  host: HTMLElement,
  grid: Omit<GridOptions, "theme">,
  signal: AbortSignal,
  addons: readonly SheetwriteAddon[] = [],
): Promise<ShowcaseShell | null> {
  await whenStylesReady();

  let shell: SpreadsheetShell;
  try {
    shell = await createSpreadsheetShell(host, {
      ribbon: { mode: "auto" },
      grid: {
        ...grid,
        theme: siteGridTheme(),
        engine: { addons: [dashboardsAddon(), pivotsAddon(), ...addons] },
        signal,
      },
    });
  } catch (error) {
    if (signal.aborted) return null;
    throw error;
  }
  const stop_theme = observeSiteTheme(() => shell.setTheme(siteGridTheme()));
  const withdraw_workbook = shareLiveWorkbook(shell.grid);
  const stop_framing = frameOnStart(shell.grid, host);

  return {
    grid: shell.grid,
    element: shell.element,
    dispose() {
      withdraw_workbook();
      stop_framing();
      stop_theme();
      shell.destroy();
    },
  };
}

/** Throws with the transaction's first issue, so a broken setup shows on the page. */
export function requireApplied(
  result: { status: string; issues?: ReadonlyArray<{ message: string }> },
  what: string,
): void {
  if (result.status === "applied") return;

  throw new Error(`${what} failed: ${result.issues?.[0]?.message ?? result.status}`);
}

/**
 * Resolves once the shell's ribbon has mounted. The ribbon loads in a chunk
 * of its own after the grid, holding its place with a placeholder until it
 * arrives (or the toolbar takes its place if the chunk fails), so a step that
 * runs as soon as the grid is ready can find no ribbon yet.
 */
function ribbon_mounted(shell: HTMLElement): Promise<void> {
  const PLACEHOLDER = '.sheetwrite-chrome-placeholder[data-chrome="ribbon"]';
  const { promise, resolve } = Promise.withResolvers<void>();
  if (shell.querySelector(PLACEHOLDER) === null) {
    resolve();
    return promise;
  }

  const observer = new MutationObserver(() => {
    if (shell.querySelector(PLACEHOLDER) !== null) return;
    observer.disconnect();
    resolve();
  });
  observer.observe(shell, { childList: true, subtree: true });
  return promise;
}

/**
 * Press a ribbon command as a reader would: select its tab, then click the
 * button with its `data-command`. Panels that only the ribbon opens, such as
 * Queries & Connections or Relationships, open this way. Waits for the
 * ribbon to mount first.
 */
export async function pressRibbonCommand(
  shell: HTMLElement,
  tabLabel: string,
  command: string,
): Promise<void> {
  await ribbon_mounted(shell);
  const tab = Array.from(shell.querySelectorAll<HTMLButtonElement>('[role="tab"]')).find(
    (candidate) => candidate.textContent === tabLabel,
  );
  if (!tab) throw new Error(`The ribbon has no ${tabLabel} tab`);
  tab.click();
  const button = shell.querySelector<HTMLElement>(`[data-command="${command}"]`);
  if (!button) throw new Error(`The ${tabLabel} tab has no ${command} command`);
  button.click();
}

/** The listeners of a scenario's snapshot. */
export function createListeners() {
  const listeners = new Set<() => void>();

  return {
    subscribe(listener: () => void): () => void {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    notify(): void {
      for (const listener of listeners) listener();
    },
  };
}
