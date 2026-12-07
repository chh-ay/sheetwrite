// Excel's contextual tabs: a tab that shows only while the active cell is in
// an object, such as Table Design in a table, or PivotTable Analyze and Design
// in a PivotTable. It comes after the built-in tabs, its name in the accent
// colour, as Excel marks them.
//
// A tab is contextual when its spec has `contextual`: a predicate on the grid
// that the ribbon reads again on every selection and document change, so the
// tab comes and goes with the active cell. A selected contextual tab that
// stops applying hands the selection to Home. Give the tab a `shortLabel` when
// its name is long: a narrow ribbon shows it while the tab is selected.
//
// Register a tab by adding its spec here; its commands need no `available` of
// their own, and the toolbar leaves contextual commands out.

import { CHART_DESIGN_TAB } from "./chart-ribbon.js";
import type { RibbonTabSpec } from "./command-spec.js";
import { PIVOT_ANALYZE_TAB, PIVOT_DESIGN_TAB } from "./pivot-ribbon.js";
import { SLICER_TAB, TIMELINE_TAB } from "./slicer-ribbon.js";
import { TABLE_DESIGN_TAB } from "./table-ribbon.js";

/** The contextual tabs, in the order Excel shows them after the built-in tabs. */
export const CONTEXTUAL_TABS: readonly RibbonTabSpec[] = [
  TABLE_DESIGN_TAB,
  PIVOT_ANALYZE_TAB,
  PIVOT_DESIGN_TAB,
  CHART_DESIGN_TAB,
  SLICER_TAB,
  TIMELINE_TAB,
];
