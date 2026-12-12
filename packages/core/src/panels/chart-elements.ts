// Excel's Chart Elements button (+) beside a selected chart: a flyout of
// check boxes, Axis Titles, Chart Title, Data Labels, Data Table, Gridlines
// and Legend, each one `grid.setChart`, so one undo step, and More Options…
// for the Format pane.

import {
  type ChartElement,
  chartHasAxisTitles,
  chartHasDataTable,
  hasChartElement,
  setChartElement,
} from "../chart-design.js";
import { h } from "../dom.js";
import { fitPopup, popupPosition } from "../menu-surface.js";
import type { ChartDefinition, ChartRef } from "../types/chart.js";
import type { Grid } from "../types/grid.js";
import { panelCheckbox } from "./panel-dom.js";

const ELEMENTS: readonly (readonly [ChartElement, string])[] = [
  ["axes", "Axes"],
  ["axisTitles", "Axis Titles"],
  ["chartTitle", "Chart Title"],
  ["dataLabels", "Data Labels"],
  ["dataTable", "Data Table"],
  ["gridlines", "Gridlines"],
  ["legend", "Legend"],
];

/** Pies and doughnuts have no axes, so Excel leaves out their axis elements. */
const AXIS_ELEMENTS: ReadonlySet<ChartElement> = new Set(["axes", "axisTitles", "gridlines"]);

/** Pixels between the Chart Elements button and its flyout. */
const POPUP_GAP = 4;

/**
 * Open the Chart Elements flyout of chart `ref` beside `anchor`. Escape, a
 * press outside or the button again closes it; `moreOptions` opens the
 * Format pane. Returns the closer.
 */
export function openChartElements(
  grid: Grid,
  ref: ChartRef,
  anchor: HTMLElement,
  moreOptions: () => void,
): () => void {
  const read = (): ChartDefinition | null =>
    grid.getCharts(ref.sheet).find((chart) => chart.id === ref.id) ?? null;
  const chart = read();
  const surface = h("div", {
    class: "sheetwrite-popover sheetwrite-chart-elements",
    role: "dialog",
    "aria-label": "Chart Elements",
  });
  if (chart === null) return () => {};

  const round = chart.kind === "pie" || chart.kind === "doughnut";
  for (const [element, label] of ELEMENTS) {
    if (round && AXIS_ELEMENTS.has(element)) continue;
    if (element === "axisTitles" && !chartHasAxisTitles(chart.kind)) continue;
    // Excel offers a data table only on the kinds that draw one.
    if (element === "dataTable" && !chartHasDataTable(chart.kind)) continue;
    const { element: row, box } = panelCheckbox(label, hasChartElement(chart, element));
    box.addEventListener("change", () => {
      const current = read();
      if (current !== null)
        grid.setChart(setChartElement(current, element, box.checked), ref.sheet);
    });
    surface.appendChild(row);
  }
  const more = h("button", { type: "button", class: "sheetwrite-button" }, "More Options…");
  surface.append(more);

  const close = (): void => {
    surface.remove();
    document.removeEventListener("pointerdown", on_outside, true);
    document.removeEventListener("keydown", on_key, true);
    anchor.setAttribute("aria-expanded", "false");
  };
  const on_outside = (event: PointerEvent): void => {
    if (!surface.contains(event.target as Node) && event.target !== anchor) close();
  };
  // On the document: WebKit leaves focus on the page, not the box, after a click on a check box.
  const on_key = (event: KeyboardEvent): void => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    close();
    anchor.focus();
  };
  more.addEventListener("click", () => {
    close();
    moreOptions();
  });
  document.addEventListener("pointerdown", on_outside, true);
  document.addEventListener("keydown", on_key, true);

  // Inside the grid, so the flyout takes the grid's theme.
  (anchor.closest(".sheetwrite") ?? document.body).appendChild(surface);
  anchor.setAttribute("aria-expanded", "true");
  // Beside the button, as Excel's flyout opens to the right of it.
  const box = anchor.getBoundingClientRect();
  const beside = { left: box.right + POPUP_GAP, top: box.top, bottom: box.top };
  const size = fitPopup(surface, beside, { side: "below", gap: 0 });
  const { left, top } = popupPosition(beside, size, { side: "below", gap: 0 });
  surface.style.left = `${left}px`;
  surface.style.top = `${top}px`;
  surface.querySelector("input")?.focus();
  return close;
}
