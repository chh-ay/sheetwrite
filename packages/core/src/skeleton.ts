// The grid's loading skeleton: static DOM and CSS (`.sheetwrite-skeleton` in
// grid.css) that stands where the grid will paint while the engine downloads
// and compiles, the workbook loads and the renderer starts. It never animates
// the canvas; its only motion is an opt-in CSS shimmer. It is drawn from the
// numbers the grid paints with, so the first frame lands on its lines.

import { DEFAULT_COL_WIDTH } from "./column-width.js";
import { h } from "./dom.js";
import { adaptiveRowHeaderWidth, DEFAULT_THEME } from "./grid.js";
import { ribbonIsCompact } from "./ribbon/ribbon-metrics.js";
import { isStore } from "./store/engine-registry.js";
import { resolveActiveSheet } from "./store/ranges.js";
import type { GridOptions } from "./types/grid.js";

/** The grid options the skeleton is sized from; pass the ones you give the grid. */
export type GridSkeletonOptions = Partial<
  Pick<GridOptions, "workbook" | "theme" | "config" | "presentation">
>;

/** Column lines stop here, past the widest screens. */
const MAX_LINES_WIDTH = 3840;
/** At most this many columns of their own widths; a narrow-column sheet stays a short style. */
const MAX_COLUMNS = 64;
const GRID_LINE = "var(--sheetwrite-grid-line)";

/**
 * The column lines. A spreadsheet fills the width with default columns after
 * the sheet's own; a data grid shows only its own. A line is the last pixel
 * of its column, where the canvas draws it.
 */
function column_lines(widths: readonly number[], fills: boolean): string {
  const first = widths[0] ?? DEFAULT_COL_WIDTH;
  if (fills && widths.every((width) => width === first)) {
    return `repeating-linear-gradient(to right,transparent 0 ${first - 1}px,${GRID_LINE} 0 ${first}px)`;
  }

  const stops: string[] = [];
  let right = 0;
  const count = fills ? MAX_COLUMNS : Math.min(MAX_COLUMNS, widths.length);
  for (let index = 0; index < count && right < MAX_LINES_WIDTH; index++) {
    const width = widths[index] ?? DEFAULT_COL_WIDTH;
    if (width <= 0) continue;

    right += width;
    stops.push(`transparent 0 ${right - 1}px`, `${GRID_LINE} 0 ${right}px`);
  }
  // The last colour would otherwise run on to the edge.
  stops.push("transparent 0");
  return `linear-gradient(to right,${stops.join(",")})`;
}

/**
 * The skeleton's geometry as CSS custom properties, for the element with the
 * `sheetwrite-skeleton` class: the toolbar or ribbon and the sheet tabs when
 * `config` shows them, then the headers, rows and columns of the active sheet
 * at the theme's sizes. Framework adapters put it on their built-in skeleton;
 * {@link renderGridSkeleton} uses it for a vanilla host.
 *
 * @param options - The options the grid will be created with.
 * @param width - The host's width in CSS pixels, which an automatic ribbon
 *   needs to choose its layout; omitted, the ribbon takes its full layout.
 * @returns CSS custom properties, keyed by their names.
 */
export function gridSkeletonStyle(
  options: GridSkeletonOptions = {},
  width = Number.POSITIVE_INFINITY,
): Record<string, string> {
  const { config } = options;
  const workbook =
    options.workbook && isStore(options.workbook)
      ? options.workbook.getWorkbook()
      : options.workbook;
  const theme = { ...DEFAULT_THEME, ...options.theme };
  const sheet = workbook
    ? workbook.sheets.find(
        (candidate) => candidate.id === resolveActiveSheet(workbook.sheets, workbook.activeSheet),
      )
    : undefined;

  // The grid shows its toolbar for any `config` that does not turn it off.
  // The chrome's heights come from the stylesheet, which derives them from
  // the text size and density (ribbon.css and tabs.css).
  const ribbon = config?.ribbon;
  const ribbon_layout = typeof ribbon === "object" ? ribbon : {};
  const top =
    !config || config.toolbar === false
      ? "0px"
      : ribbon && !Array.isArray(config.toolbar)
        ? ribbonIsCompact(width, ribbon_layout.mode, ribbon_layout.compactWidth)
          ? "var(--sheetwrite-chrome-ribbon-compact)"
          : "var(--sheetwrite-chrome-ribbon)"
        : "var(--sheetwrite-chrome-row)";
  const bottom = config?.tabs === false ? "0px" : "var(--sheetwrite-chrome-tabbar)";

  return {
    "--sheetwrite-skeleton-top": top,
    "--sheetwrite-skeleton-bottom": bottom,
    "--sheetwrite-skeleton-header": `${theme.headerHeight}px`,
    "--sheetwrite-skeleton-gutter": `${adaptiveRowHeaderWidth(theme, sheet?.rowCount ?? 0)}px`,
    "--sheetwrite-skeleton-row": `${theme.rowHeight}px`,
    "--sheetwrite-skeleton-columns": column_lines(
      sheet?.columns.map((column) => column.width) ?? [],
      options.presentation !== "data-grid",
    ),
  };
}

/**
 * Shows the grid's loading skeleton in `host` before the grid exists, for a
 * page that does not use a framework adapter (the adapters show it on their
 * own). Call it first, then load the engine and create the grid with the
 * same options: `createGrid` keeps the skeleton over its host until its
 * first frame is painted, then removes it. The host is
 * `aria-busy` meanwhile.
 *
 * @example
 * ```ts
 * import { createGrid, initSheetwrite, renderGridSkeleton, type Workbook } from "@sheetwrite/core";
 *
 * export async function openGrid(host: HTMLElement, workbook: Workbook) {
 *   const options = { workbook, config: { toolbar: true } };
 *   renderGridSkeleton(host, options);
 *   await initSheetwrite();
 *   return createGrid(host, options);
 * }
 * ```
 * @param host - The element the grid will be created in; give it its size first.
 * @param options - The options the grid will be created with.
 * @returns Removes the skeleton, for a page that does not create the grid after all.
 */
export function renderGridSkeleton(
  host: HTMLElement,
  options: GridSkeletonOptions = {},
): () => void {
  host.classList.add("sheetwrite");
  host.setAttribute("aria-busy", "true");
  const skeleton = h("div", { class: "sheetwrite-skeleton", "aria-hidden": "true" });
  for (const [name, value] of Object.entries(gridSkeletonStyle(options, host.clientWidth))) {
    skeleton.style.setProperty(name, value);
  }
  host.appendChild(skeleton);

  return () => {
    skeleton.remove();
    host.removeAttribute("aria-busy");
  };
}
