// Worksheet slicers and timelines: floating objects that filter PivotTables.
// They keep no selection of their own: the filters of the PivotTables they
// connect to are the selection, as an Excel slicer cache keeps its items in
// step with the PivotTable fields it filters.

import type { ChartAnchor } from "./chart.js";

/** How a slicer shows items that no row has under the other filters, as Excel's Slicer Settings name them. */
export type SlicerItemsWithNoData = "dim" | "hide" | "show";

/** The time level of a timeline, as its Time Level menu offers it. */
export type TimelineLevel = "years" | "quarters" | "months" | "days";

/**
 * Excel's slicer: the items of one PivotTable field as buttons. Selecting
 * items sets the keep-list filter of `field` on every PivotTable in
 * `pivots` (Report Connections); Clear Filter removes it.
 */
export interface Slicer {
  /** Tags the object as a slicer. */
  kind: "slicer";
  /** Stable ID, unique in the workbook among slicers and timelines. */
  id: string;
  /** Excel's slicer Name, unique in the workbook among slicers and timelines. */
  name: string;
  /** Header text (Excel's Caption); absent shows the field name. */
  caption?: string;
  /** Excel's Display header; absent shows it. */
  showHeader?: boolean;
  /** Where the slicer sits on its sheet, and its size. */
  anchor: ChartAnchor;
  /**
   * `PivotDefinition.id` of each PivotTable the slicer filters, in any
   * sheet. All read the same source, as Excel connects a slicer only to
   * PivotTables that share a data source. IDs of removed PivotTables are
   * ignored.
   */
  pivots: string[];
  /** Zero-based index of the source field the slicer lists. */
  field: number;
  /** Columns of buttons, 1 to 20; absent is 1. */
  columns?: number;
  /** Button height in CSS pixels; absent is Excel's 0.26 inch. */
  buttonHeight?: number;
  /** Button width in CSS pixels; absent fills the slicer's width. */
  buttonWidth?: number;
  /** Slicer style, such as `SlicerStyleDark2`; absent is `SlicerStyleLight1`. */
  style?: string;
  /** Item order; absent sorts ascending. */
  descending?: boolean;
  /** Items with no data under the other filters; absent is `"dim"`. */
  itemsWithNoData?: SlicerItemsWithNoData;
}

/**
 * Excel's timeline: the dates of one PivotTable field as a band of years,
 * quarters, months or days. A selected span sets the date filter of `field`
 * on every PivotTable in `pivots`; Clear Filter removes it.
 */
export interface Timeline {
  /** Tags the object as a timeline. */
  kind: "timeline";
  /** Stable ID, unique in the workbook among slicers and timelines. */
  id: string;
  /** Excel's timeline Name, unique in the workbook among slicers and timelines. */
  name: string;
  /** Header text (Excel's Caption); absent shows the field name. */
  caption?: string;
  /** Excel's Header option; absent shows it. */
  showHeader?: boolean;
  /** Excel's Selection Label option; absent shows it. */
  showSelectionLabel?: boolean;
  /** Excel's Time Level option; absent shows it. */
  showTimeLevel?: boolean;
  /** Excel's Scrollbar option; absent shows it. */
  showScrollbar?: boolean;
  /** Where the timeline sits on its sheet, and its size. */
  anchor: ChartAnchor;
  /** `PivotDefinition.id` of each PivotTable the timeline filters; see {@link Slicer.pivots}. */
  pivots: string[];
  /** Zero-based index of the source field of dates the timeline shows. */
  field: number;
  /** The periods the band shows; absent is `"months"`. */
  level?: TimelineLevel;
  /** Timeline style, such as `TimeSlicerStyleDark2`; absent is `TimeSlicerStyleLight1`. */
  style?: string;
}

/** A slicer or a timeline on a worksheet. */
export type SheetSlicer = Slicer | Timeline;
