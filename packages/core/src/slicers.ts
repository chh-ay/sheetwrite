// Worksheet slicers and timelines: their shape, and the PivotTable filters
// that are their selection. A slicer keeps no selection of its own: it shows
// the item choice in its field on the first PivotTable it filters, and a click
// sets that choice on every PivotTable it filters, as an Excel slicer cache
// keeps its items in step with the fields of its PivotTables.

import { type ChartAxisEdit, rebaseChartAnchor, sanitizeChartAnchor } from "./chart-definition.js";
import { itemChoice, listedItems } from "./pivot-item-choice.js";
import { dataProperties, hasControlCharacters, isPlainRecord, ownValue } from "./plain-data.js";
import type { SheetId } from "./types/coordinates.js";
import type { DocumentOp, Sheet } from "./types/document.js";
import type { PivotDateFilter, PivotDefinition, PivotItemChoice } from "./types/pivot.js";
import type { SheetSlicer, Slicer, Timeline } from "./types/slicer.js";

/** What the slicer checks read of a sheet: a live sheet or a snapshot's. */
type SlicerSheet = Pick<Sheet, "id" | "pivots" | "slicers">;

/** Most slicers and timelines one sheet may hold. */
export const MAX_SLICERS_PER_SHEET = 100;
/** Longest ID, name or caption; Excel's slicer names stop at 255 characters too. */
const MAX_SLICER_TEXT = 255;
/** Most PivotTables one slicer filters. */
const MAX_SLICER_PIVOTS = 1_000;
/** Excel's largest field index in a pivot source, as the pivot validation allows. */
const MAX_SLICER_FIELD = 16_383;
/** Excel's Columns range on the Slicer tab. */
const MAX_SLICER_COLUMNS = 20_000;
/** Largest button side in CSS pixels; the largest canvas edge browsers allocate. */
const MAX_BUTTON_PIXELS = 32_767;

const SLICER_KEYS = new Set([
  "kind",
  "id",
  "name",
  "caption",
  "showHeader",
  "anchor",
  "pivots",
  "field",
  "columns",
  "buttonHeight",
  "buttonWidth",
  "style",
  "descending",
  "itemsWithNoData",
]);
const TIMELINE_KEYS = new Set([
  "kind",
  "id",
  "name",
  "caption",
  "showHeader",
  "showSelectionLabel",
  "showTimeLevel",
  "showScrollbar",
  "anchor",
  "pivots",
  "field",
  "level",
  "style",
]);
const ITEMS_WITH_NO_DATA: ReadonlySet<unknown> = new Set(["dim", "hide", "show"]);
const TIMELINE_LEVELS: ReadonlySet<unknown> = new Set(["years", "quarters", "months", "days"]);

function is_text(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.length > 0 &&
    value.length <= MAX_SLICER_TEXT &&
    !hasControlCharacters(value)
  );
}

function is_index(value: unknown, max: number): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 && value <= max;
}

function is_pixels(value: unknown): value is number {
  return (
    typeof value === "number" && Number.isFinite(value) && value > 0 && value <= MAX_BUTTON_PIXELS
  );
}

function is_pivot_list(value: unknown): value is string[] {
  return (
    Array.isArray(value) &&
    value.length <= MAX_SLICER_PIVOTS &&
    value.every(is_text) &&
    new Set(value).size === value.length
  );
}

/** Whether each optional key of `record` is absent or passes its check. */
function optional(
  record: Record<string, unknown>,
  checks: Readonly<Record<string, (value: unknown) => boolean>>,
): boolean {
  return Object.entries(checks).every(
    ([key, check]) => record[key] === undefined || check(record[key]),
  );
}

const is_boolean = (value: unknown): boolean => typeof value === "boolean";

/**
 * Validate one untrusted slicer or timeline and return an independent plain
 * copy, or null when a key is missing, unknown, mistyped or out of bounds.
 * Whether its PivotTables exist and share a source is checked on the sheet.
 */
export function sanitizeSlicer(value: unknown): SheetSlicer | null {
  const kind = typeof value === "object" && value !== null ? Reflect.get(value, "kind") : null;
  const record = dataProperties(value, kind === "timeline" ? TIMELINE_KEYS : SLICER_KEYS);
  if (!record || (kind !== "slicer" && kind !== "timeline")) return null;
  const anchor = sanitizeChartAnchor(record.anchor);
  if (
    !anchor ||
    !is_text(record.id) ||
    !is_text(record.name) ||
    !is_pivot_list(record.pivots) ||
    !is_index(record.field, MAX_SLICER_FIELD) ||
    !optional(record, { caption: is_text, style: is_text, showHeader: is_boolean })
  ) {
    return null;
  }
  const common = {
    id: record.id,
    name: record.name,
    anchor,
    pivots: [...record.pivots],
    field: record.field,
  };
  // Optional keys keep their value only when present, so copies compare equal.
  const present = (keys: readonly string[]) =>
    Object.fromEntries(
      keys.flatMap((key) => (record[key] === undefined ? [] : [[key, record[key]]])),
    );
  if (kind === "timeline") {
    const valid = optional(record, {
      showSelectionLabel: is_boolean,
      showTimeLevel: is_boolean,
      showScrollbar: is_boolean,
      level: (level) => TIMELINE_LEVELS.has(level),
    });
    if (!valid) return null;
    return {
      kind,
      ...common,
      ...present([
        "caption",
        "showHeader",
        "showSelectionLabel",
        "showTimeLevel",
        "showScrollbar",
        "level",
        "style",
      ]),
    } as Timeline;
  }
  const valid = optional(record, {
    columns: (columns) => is_index(columns, MAX_SLICER_COLUMNS) && columns !== 0,
    buttonHeight: is_pixels,
    buttonWidth: is_pixels,
    descending: is_boolean,
    itemsWithNoData: (setting) => ITEMS_WITH_NO_DATA.has(setting),
  });
  if (!valid) return null;
  return {
    kind,
    ...common,
    ...present([
      "caption",
      "showHeader",
      "columns",
      "buttonHeight",
      "buttonWidth",
      "style",
      "descending",
      "itemsWithNoData",
    ]),
  } as Slicer;
}

/**
 * The slicers and timelines of a sheet after one row or column edit of it.
 * An unchanged list keeps its identity, so a list captured for undo stays exact.
 */
export function rebaseSlicers(slicers: SheetSlicer[], edit: ChartAxisEdit): SheetSlicer[] {
  let changed = false;
  const next = slicers.map((slicer) => {
    const anchor = rebaseChartAnchor(slicer.anchor, edit);
    if (anchor === slicer.anchor) return slicer;
    changed = true;
    return { ...slicer, anchor };
  });
  return changed ? next : slicers;
}

/** Every slicer and timeline of the workbook, with the sheet that holds it. */
export function workbookSlicers(
  sheets: readonly SlicerSheet[],
): { sheet: SheetId; slicer: SheetSlicer }[] {
  return sheets.flatMap((sheet) =>
    (sheet.slicers ?? []).map((slicer) => ({ sheet: sheet.id, slicer })),
  );
}

/** The PivotTables `slicer` filters that exist, in its order, each with its sheet. */
export function slicerPivots(
  sheets: readonly SlicerSheet[],
  slicer: SheetSlicer,
): { sheet: SheetId; pivot: PivotDefinition }[] {
  const found = new Map<string, { sheet: SheetId; pivot: PivotDefinition }>();
  for (const sheet of sheets) {
    for (const pivot of sheet.pivots ?? []) {
      if (slicer.pivots.includes(pivot.id)) found.set(pivot.id, { sheet: sheet.id, pivot });
    }
  }
  return slicer.pivots.flatMap((id) => {
    const entry = found.get(id);
    return entry === undefined ? [] : [entry];
  });
}

/** The items that `slicer` keeps: the choice in its field on its first PivotTable; undefined keeps every item. */
export function slicerSelection(
  sheets: readonly SlicerSheet[],
  slicer: Slicer,
): PivotItemChoice | undefined {
  const first = slicerPivots(sheets, slicer)[0]?.pivot;
  return first && itemChoice(first, slicer.field);
}

/**
 * Whether `slicer` may sit on `owner`: a worksheet with its anchor cell, an
 * ID and a name no other slicer or timeline of the workbook has, and
 * PivotTables that share one source, as Excel connects a slicer only to
 * PivotTables of one data source.
 */
export function slicerAdmitted(
  slicer: SheetSlicer,
  owner: SlicerSheet & Pick<Sheet, "kind" | "rowCount" | "columns">,
  sheets: readonly SlicerSheet[],
): boolean {
  if (owner.kind === "dashboard") return false;
  // A sheet emptied by row deletion keeps its slicers pinned at the origin.
  if (
    slicer.anchor.row >= Math.max(1, owner.rowCount) ||
    slicer.anchor.col >= Math.max(1, owner.columns.length)
  ) {
    return false;
  }
  const placed = workbookSlicers(sheets);
  if (placed.some(({ sheet, slicer: other }) => other.id === slicer.id && sheet !== owner.id)) {
    return false;
  }
  if (placed.some(({ slicer: other }) => other.id !== slicer.id && other.name === slicer.name)) {
    return false;
  }
  const sources = new Set(
    slicerPivots(sheets, slicer).map(({ pivot }) => JSON.stringify(pivot.source)),
  );
  return sources.size <= 1;
}

/** The days `timeline` keeps: its field's date filter on its first PivotTable; undefined keeps every date. */
export function timelineSelection(
  sheets: readonly SlicerSheet[],
  timeline: Timeline,
): PivotDateFilter | undefined {
  const first = slicerPivots(sheets, timeline)[0]?.pivot;
  return first?.dateFilters?.find((filter) => filter.field === timeline.field);
}

/** The items that a slicer keeps, or the first and last day of a timeline. */
export type SlicerChoice = PivotItemChoice | { start: number; end: number };

/** Why `selection` can't be one of a slicer of `kind`. A list of items alone would otherwise clear the filter. */
export function selectionProblem(
  kind: SheetSlicer["kind"],
  selection: unknown,
): string | undefined {
  if (kind === "timeline") {
    const has_days =
      isPlainRecord(selection) &&
      typeof ownValue(selection, "start") === "number" &&
      typeof ownValue(selection, "end") === "number";
    return has_days ? undefined : "The selection of a timeline has a start and an end, or is null";
  }
  const listed = isPlainRecord(selection) ? listedItems(selection) : undefined;
  if (typeof listed === "string") return listed;
  return listed ? undefined : "The selection of a slicer has only or allBut, or is null";
}

/** `pivot` with the selection of a slicer or timeline on `field`; `undefined` clears it. */
function with_selection(
  pivot: PivotDefinition,
  kind: SheetSlicer["kind"],
  field: number,
  selection: SlicerChoice | undefined,
): PivotDefinition {
  if (kind === "slicer") {
    const filters = (pivot.filters ?? []).filter((filter) => filter.field !== field);
    if (selection !== undefined && !("start" in selection)) filters.push({ field, ...selection });
    return { ...pivot, filters };
  }
  const dates = (pivot.dateFilters ?? []).filter((filter) => filter.field !== field);
  if (selection !== undefined && "start" in selection) {
    dates.push({ field, start: selection.start, end: selection.end });
  }
  return { ...pivot, dateFilters: dates };
}

/**
 * The operations that give every PivotTable of `slicer` a new selection:
 * the items to keep for a slicer, the first and last day for a timeline, or
 * `undefined` for Clear Filter. One transaction of them is one undo step.
 */
export function slicerSelectionOps(
  sheets: readonly SlicerSheet[],
  slicer: SheetSlicer,
  selection: SlicerChoice | undefined,
): DocumentOp[] {
  return slicerPivots(sheets, slicer).map(({ sheet, pivot }) => ({
    op: "setPivot",
    sheet,
    pivot: with_selection(pivot, slicer.kind, slicer.field, selection),
  }));
}

/**
 * Excel's Report Connections: `slicer` filters the PivotTables `pivots` from
 * now on. A newly connected PivotTable takes the current selection, and a
 * disconnected one loses it, so the selection no longer filters it.
 */
export function reportConnectionOps(
  sheets: readonly SlicerSheet[],
  owner: SheetId,
  slicer: SheetSlicer,
  pivots: readonly string[],
): DocumentOp[] {
  const selection =
    slicer.kind === "slicer" ? slicerSelection(sheets, slicer) : timelineSelection(sheets, slicer);
  const ops: DocumentOp[] = [
    { op: "setSlicer", sheet: owner, slicer: { ...slicer, pivots: [...pivots] } },
  ];
  for (const sheet of sheets) {
    for (const pivot of sheet.pivots ?? []) {
      const was = slicer.pivots.includes(pivot.id);
      const is = pivots.includes(pivot.id);
      if (was === is) continue;
      ops.push({
        op: "setPivot",
        sheet: sheet.id,
        pivot: with_selection(pivot, slicer.kind, slicer.field, is ? selection : undefined),
      });
    }
  }
  return ops;
}
