/** Zoom limits of `Grid.setZoom`, Excel's 10 % and 400 %; the ribbon shows them as percents. */
export const ZOOM_MIN = 0.1;
export const ZOOM_MAX = 4;
/** Horizontal cell text padding, in CSS pixels, removed before row auto-fit wraps text. */
export const CELL_TEXT_HORIZONTAL_PADDING = 12;
/** Fill-handle pointer tolerance on each axis, in CSS pixels. */
export const FILL_HANDLE_HIT_RADIUS = 5;
/** A finger's fill-handle tolerance on each axis: half of a 44 px touch target. */
export const FILL_HANDLE_TOUCH_HIT_RADIUS = 22;
/** Finger travel, in CSS pixels, that still makes a tap rather than a scroll or a drag. */
export const TAP_SLOP = 10;
/** ID of the one sheet of a workbook built from adapter rows; row bridges default to it. */
export const DEFAULT_SHEET_ID = "sheet1";
/** Default maximum number of distinct values read for filters and pivots. */
export const DEFAULT_DISTINCT_VALUES_LIMIT = 1000;

/** Excel's limits for the alignment of a cell. */
export const MAX_CELL_INDENT = 250;
export const MAX_TEXT_ROTATION = 90;
