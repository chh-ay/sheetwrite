// The formulas demo's engine: the orders ledger and the dashboard's formulas,
// loaded once the grid comes near the viewport (FormulasStage.tsx).
import "@sheetwrite/core/styles.css";
import "@sheetwrite/core/shell.css";
import { observeSiteTheme } from "@docs/lib/site-theme.js";
import { whenStylesReady } from "@docs/lib/styles-ready.js";
import {
  ANALYSIS_SHEET_ID,
  apacPromotionOps,
  buildOrdersLedger,
  createFormulasWorkbook,
  FORMULA_PANELS,
  formulaDashboardOps,
  ORDER_ROWS,
  PLAYGROUND,
} from "@docs/showcases/scenarios/formulas.js";
import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import {
  createGrid,
  type DocumentOp,
  type Grid,
  type HighlightRange,
  initSheetwrite,
} from "@sheetwrite/core";
import { createFormulaBar, createNameBox } from "@sheetwrite/core/shell";

import { frameOnStart } from "../lib/first-view.js";
import { fitColumnsToHost, flashCells, openAtTopLeft } from "../lib/grid-view.js";

declare global {
  interface Window {
    __sheetwriteFormulasGrid?: Grid;
  }
}

/** One timed recalculation, as the panel reports it. */
export interface Recalc {
  readonly label: string;
  readonly cells: number;
  readonly ms: number;
}

export interface FormulasWorkbook {
  readonly grid: Grid;
  /** The first calculation of the dashboard, timed. */
  readonly firstRecalc: Recalc;
  /** The first value of the formula anchored at `row`, `col` on the Analysis sheet. */
  describeResult(row: number, col: number): string;
  /**
   * Runs the APAC promotion, or puts back the cells it changed. The page holds
   * those writes, not Grid history, because a later edit (such as a playground
   * formula) would otherwise be the one that `grid.undo()` removes.
   */
  togglePromotion(): Recalc | null;
  readonly promoted: () => boolean;
  /** Writes the playground formula and returns its first value, timed. */
  runDraft(draft: string): { result: string; ms: number };
  dispose(): void;
}

interface FormulasHandlers {
  /** "Follow this formula" from the context menu, on a dashboard panel. */
  readonly onFollow: (panelId: string) => void;
  readonly onActiveSheet: (sheet: string) => void;
  readonly onChange: () => void;
}

/**
 * Starts the engine and the formula workbook in `host`, with its name box
 * and formula bar in `formulaHost`; null when the page left first.
 */
export async function startFormulasWorkbook(
  host: HTMLElement,
  formulaHost: HTMLElement,
  handlers: FormulasHandlers,
  isDisposed: () => boolean,
): Promise<FormulasWorkbook | null> {
  await initSheetwrite();
  if (isDisposed()) return null;
  await whenStylesReady();
  if (isDisposed()) return null;
  const ledger = buildOrdersLedger();
  const workbook = createFormulasWorkbook();
  for (const sheet of workbook.sheets) {
    fitColumnsToHost(sheet.columns, host.clientWidth, sheet.rowCount);
  }
  let grid_ref: Grid | null = null;
  const grid = createGrid(host, {
    workbook,
    data: ledger.data,
    presentation: "data-grid",
    theme: siteGridTheme(),
    config: {
      toolbar: false,
      contextMenu: (context) => [
        { action: "copy", label: "Copy result" },
        {
          label: "Follow this formula",
          visible: context.cell !== null && Boolean(grid_ref?.store.getFormula(context.cell)),
          onClick(instance, cell) {
            if (!cell) return;
            const panel = FORMULA_PANELS.find(
              (candidate) =>
                cell.sheet === ANALYSIS_SHEET_ID &&
                candidate.row === cell.row &&
                candidate.col === cell.col,
            );
            if (panel) handlers.onFollow(panel.id);
            instance.beginEdit(cell.row, cell.col);
          },
        },
        { action: "separator" },
        { action: "exportXlsx", label: "Export formula workbook" },
      ],
    },
  });
  grid_ref = grid;
  window.__sheetwriteFormulasGrid = grid;
  const started = performance.now();
  grid.store.applyTransaction({ patches: formulaDashboardOps() });
  const first_recalc: Recalc = {
    label: "First calculation of the dashboard",
    cells: ORDER_ROWS * 8,
    ms: performance.now() - started,
  };
  grid.setActiveSheet(ANALYSIS_SHEET_ID);
  const first = FORMULA_PANELS[0];
  openAtTopLeft(grid, { sheet: ANALYSIS_SHEET_ID, row: first.row, col: first.col });
  const pieces = [createNameBox(formulaHost, grid), createFormulaBar(formulaHost, grid)];
  const unsubscribes = [
    grid.on("active-sheet", ({ sheet }) => handlers.onActiveSheet(sheet)),
    grid.on("change", () => handlers.onChange()),
    observeSiteTheme(() => grid.replaceTheme(siteGridTheme())),
    frameOnStart(grid, host),
  ];
  // Canvas text is measured with the web font; repaint once it has loaded.
  void document.fonts.ready.then(() => {
    if (!isDisposed()) grid.replaceTheme(siteGridTheme());
  });

  const describe_result = (row: number, col: number): string => {
    const value = grid.store.getCell({ sheet: ANALYSIS_SHEET_ID, row, col }).resolved;
    if (value === null || value === undefined || value === "") return "Empty";
    return typeof value === "number" ? value.toLocaleString("en-US") : String(value);
  };
  const analysis = workbook.sheets.find((sheet) => sheet.id === ANALYSIS_SHEET_ID);
  const analysis_rows = analysis?.rowCount ?? 0;
  const analysis_cols = analysis?.columns.length ?? 0;
  const read_analysis = () =>
    Array.from({ length: analysis_rows * analysis_cols }, (_, index) => {
      const row = Math.floor(index / analysis_cols);
      return grid.store.getCell({ sheet: ANALYSIS_SHEET_ID, row, col: index % analysis_cols })
        .resolved;
    });
  /** Runs `change` with the Analysis sheet in view, then flashes every answer it moved. */
  const flash_answers = <T>(change: () => T): T => {
    const before = read_analysis();
    const result = change();
    const ranges: HighlightRange[] = [];
    read_analysis().forEach((value, index) => {
      if (value === before[index]) return;
      const addr = { row: Math.floor(index / analysis_cols), col: index % analysis_cols };
      ranges.push({ sheet: ANALYSIS_SHEET_ID, start: addr, end: addr });
    });
    if (grid.getActiveSheet() !== ANALYSIS_SHEET_ID) grid.setActiveSheet(ANALYSIS_SHEET_ID);
    flashCells(grid, ranges);
    return result;
  };

  let restore: DocumentOp[] | null = null;
  const toggle_promotion = (): Recalc | null => {
    const started = performance.now();
    if (restore) {
      const patches = restore;
      if (grid.applyTransaction({ patches }).status !== "applied") return null;
      restore = null;
      return {
        label: "Undo: the promotion is gone and every panel follows",
        cells: patches.length,
        ms: performance.now() - started,
      };
    }
    const patches = apacPromotionOps(ledger);
    const recorded: DocumentOp[] = [];
    const stop_recording = grid.on("change", ({ changes }) => {
      for (const change of changes) {
        if (change.oldValue === null) continue;
        recorded.push({ op: "set", addr: change.addr, value: change.oldValue });
      }
    });
    let applied = false;
    try {
      applied = grid.applyTransaction({ patches }).status === "applied";
    } finally {
      stop_recording();
    }
    if (!applied) return null;
    restore = recorded;
    return {
      label: "APAC promotion: +20% units on every APAC order",
      cells: patches.length,
      ms: performance.now() - started,
    };
  };
  return {
    grid,
    firstRecalc: first_recalc,
    describeResult: describe_result,
    promoted: () => restore !== null,
    togglePromotion: () => flash_answers(toggle_promotion),
    runDraft(draft) {
      const source = draft.trim().startsWith("=") ? draft.trim() : `=${draft.trim()}`;
      const addr = { sheet: ANALYSIS_SHEET_ID, row: PLAYGROUND.row, col: PLAYGROUND.col };
      const result = flash_answers(() => {
        const started = performance.now();
        grid.applyTransaction({
          patches: [{ op: "set", addr, value: { kind: "formula", src: source } }],
        });
        return {
          result: describe_result(PLAYGROUND.row, PLAYGROUND.col),
          ms: performance.now() - started,
        };
      });
      grid.setSelection({ kind: "cell", addr });
      grid.scrollToCell(addr);
      return result;
    },
    dispose() {
      for (const unsubscribe of unsubscribes) unsubscribe();
      for (const piece of pieces) piece.destroy();
      if (window.__sheetwriteFormulasGrid === grid) delete window.__sheetwriteFormulasGrid;
      grid.destroy();
    },
  };
}
