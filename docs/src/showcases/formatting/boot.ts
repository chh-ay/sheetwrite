// The formatting demo's engine, the budget and the XLSX proof, loaded once the
// budget comes near the viewport (FormattingStage.tsx).
import "@sheetwrite/core/styles.css";
import "@sheetwrite/core/shell.css";
import { observeSiteTheme } from "@docs/lib/site-theme.js";
import {
  createFormattingSnapshot,
  FORMATTING_TARGET,
  roundTripFormatting,
} from "@docs/showcases/scenarios/formatting.js";
import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import {
  createGrid,
  type Grid,
  type CellStyle,
  type Theme,
  type WorkbookSnapshot,
} from "@sheetwrite/core";
import { createFormulaBar, createNameBox } from "@sheetwrite/core/shell";

import { frameOnStart } from "../lib/first-view.js";
import { fitColumnsToHost, flashCells, markCells } from "../lib/grid-view.js";
import { shareLiveWorkbook } from "../lib/live-workbook.js";

declare global {
  interface Window {
    __sheetwriteFormattingGrid?: Grid;
  }
}

const ROW_HEIGHT = 42;
const theme = (): Partial<Theme> => ({ ...siteGridTheme(), rowHeight: ROW_HEIGHT });

export type RoundTrip = Awaited<ReturnType<typeof roundTripFormatting>>;

export interface FormattingBudget {
  /** Styles the revenue pair, B3:C3, and flashes it. */
  styleTarget(style: Partial<CellStyle>): void;
  /** Marks B3:C3 until the returned function runs. */
  markTarget(): () => void;
  /** Selects B3:C3 and opens Format Cells, as Ctrl+1 does. */
  formatTarget(): void;
  /** Exports the current edits to XLSX, decodes them and compares. */
  roundTrip(): Promise<RoundTrip>;
  dispose(): void;
}

/**
 * Starts the budget in `host` with its name box and formula bar in
 * `formulaHost`. Rejects when `signal` gives the start up.
 */
export async function startFormattingBudget(
  host: HTMLElement,
  formulaHost: HTMLElement,
  signal: AbortSignal,
): Promise<FormattingBudget> {
  const snapshot = createFormattingSnapshot();
  for (const sheet of snapshot.sheets) {
    fitColumnsToHost(sheet.columns, host.clientWidth, sheet.rowCount);
  }
  const grid = await createGrid(host, {
    snapshot,
    theme: theme(),
    config: { toolbar: false },
    signal,
  });
  grid.setSelection({ kind: "range", range: FORMATTING_TARGET });
  const pieces = [createNameBox(formulaHost, grid), createFormulaBar(formulaHost, grid)];
  window.__sheetwriteFormattingGrid = grid;
  const stop_framing = frameOnStart(grid, host);
  const stop_theme = observeSiteTheme(() => grid.replaceTheme(theme()));
  const withdraw_workbook = shareLiveWorkbook(grid);
  return {
    styleTarget(style) {
      grid.styleRange(FORMATTING_TARGET, style);
      flashCells(grid, [FORMATTING_TARGET]);
    },
    markTarget: () => markCells(grid, [FORMATTING_TARGET]),
    formatTarget() {
      grid.setSelection({ kind: "range", range: FORMATTING_TARGET });
      grid.actions.formatCells();
    },
    roundTrip: () => roundTripFormatting(grid),
    dispose() {
      withdraw_workbook();
      stop_framing();
      stop_theme();
      for (const piece of pieces) piece.destroy();
      grid.destroy();
      delete window.__sheetwriteFormattingGrid;
    },
  };
}

/**
 * Shows the re-imported workbook in `host`, following the site theme.
 * Resolves the teardown; rejects when `signal` gives the start up.
 */
export async function showImportedBudget(
  host: HTMLElement,
  snapshot: WorkbookSnapshot,
  signal: AbortSignal,
): Promise<() => void> {
  const imported = await createGrid(host, {
    snapshot,
    theme: theme(),
    config: { toolbar: false },
    signal,
  });
  const stop_theme = observeSiteTheme(() => imported.replaceTheme(theme()));
  return () => {
    stop_theme();
    imported.destroy();
  };
}
