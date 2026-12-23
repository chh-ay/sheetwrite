import type {
  CellBlock,
  CellScalar,
  CellValue,
  DashboardExport,
  DashboardItemExport,
  PivotAggregation,
  PivotCalculatedField,
  PivotDateGroupBy,
  PivotDefinition,
  PivotFieldGroup,
  PivotFieldSettings,
  PivotFilter,
  PivotDateFilter,
  PivotLabelFilter,
  PivotLabelOp,
  PivotLayout,
  PivotShowValues,
  PivotShowValuesAs,
  PivotSort,
  PivotStyle,
  PivotValueField,
  PivotValueFilter,
  PivotValueOp,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import {
  cellA1,
  type GroupItem,
  PIVOT_CALCULATED_FIELD_BASE,
  PIVOT_GROUP_FIELD_BASE,
  pivotValueCaption,
  pivotValueNumberFormat,
  type RangeRule,
  rangeBounds,
  rangeGroupItems,
  sheetNameKey,
  sortScalars,
  workbookTableNameKey,
} from "@sheetwrite/core/codec";

import { type CellRect, parseCellRect, rectA1 } from "./cell-reference.js";
import { staticCell } from "./dashboard.js";
import type { ExcelModelTables } from "./data-model.js";
import { isoDateSerial, MAIN_NS, RELATIONSHIPS_NS, serialIsoDate } from "./format.js";
import type { PivotFormulaTarget, PivotFormulaValue } from "./model/model-formula.js";
import type { ModelPivotReader } from "./model/model-pivot-read.js";
import type { ModelPivotParts } from "./model/model-pivot.js";
import {
  type ContentTypeOverride,
  type OpcPackage,
  relationshipsXml,
  relationshipTypeMatches,
} from "./opc.js";
import { type PivotAreaFields, sortScopeXml, VALUES_REFERENCE } from "./pivot-area.js";
import { axisItemsXml, isCollapsedItem } from "./pivot-axis-items.js";
import { chartFormatsXml, chartsOfPivot, type PivotTableChart } from "./pivot-chart-formats.js";
import type { ChartedPivot } from "./pivot-chart-source.js";
import { readPivotSeries } from "./pivot-columns-read.js";
import {
  itemGroupItems,
  rangePrXml,
  readItemGroups,
  readRangePr,
  samePivotItem,
} from "./pivot-groups.js";
import { checkAbort, emitWarning, isAbort, type XlsxCodecContext } from "./resources.js";
import type { StylesRegistry } from "./styles.js";
import {
  decodeXstring,
  encodeXstring,
  escapeXml,
  parseXml,
  XmlBuffer,
  type XmlElement,
  xmlAttribute,
  xmlBoolean,
  xmlChild,
  xmlChildren,
  xmlLocalName,
} from "./xml.js";
import type { ZipPart } from "./zip.js";

/*
 * Pivot tables (ECMA-376 Part 1, 18.10):
 * - A pivotTableDefinition part hangs off its sheet and names fields by cache
 *   field index; its pivotCacheDefinition part names the source range or table.
 * - The cache lists the source's fields first, then the grouped fields that
 *   are not a source field's own grouping, then the calculated fields
 *   (pivot-groups.ts reads and writes the groupings).
 * - The reader maps a pivot to a PivotDefinition only when every feature it
 *   uses maps exactly. Other pivots stay opaque parts (preservation.ts) and
 *   the reader warns.
 * - The writer emits a cache with refreshOnLoad and no records, so Excel and
 *   LibreOffice rebuild the output from the source cells when they open the
 *   file. Pivots that OOXML cannot express stay only in Sheetwrite metadata.
 *   With no records, Excel needs the items of every field a grouping groups,
 *   as dates for a date grouping, as its own save lists them; else it drops
 *   the pivot in repair.
 */

const PIVOT_TABLE_REL = `${RELATIONSHIPS_NS}/pivotTable`;
const PIVOT_CACHE_REL = `${RELATIONSHIPS_NS}/pivotCacheDefinition`;
const PIVOT_TABLE_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
const PIVOT_CACHE_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
/** The field index OOXML uses for the values pseudo-field on an axis. */
const VALUES_FIELD = -2;
const TEXT_ENCODER = new TextEncoder();
/** Shared strings longer than this need `longText` on their cache field. */
const SHORT_TEXT_LIMIT = 255;
/** Excel 2007's format version: the oldest that refreshes a cache on load. */
const PIVOT_MIN_VERSION = 3;
/**
 * The version a pivot that Excel 365 builds saves as created, updated and
 * refreshed. Excel drops the slicers and timelines of a pivot last updated
 * in Excel 2007 (version 3), which it treats as one in compatibility mode.
 */
const PIVOT_APP_VERSION = 8;
/** Excel puts one blank row between the page filters and the pivot body. */
export const PAGE_FILTER_GAP_ROWS = 1;
/** Most rendered cells kept as one pivot's saved output; core's output bound. */
const MAX_SAVED_OUTPUT_CELLS = 1_000_000;
/** Date parts from finest to coarsest, the order Excel links a date field's levels in. */
const DATE_PART_FINENESS: readonly PivotDateGroupBy[] = [
  "seconds",
  "minutes",
  "hours",
  "days",
  "months",
  "quarters",
  "years",
];
/** Each page filter column is a label cell, a value cell and a blank separator. */
export const PAGE_FILTER_COLUMN_WIDTH = 3;
export const PAGE_FILTER_SEPARATOR = 1;

/** OOXML `ST_DataConsolidateFunction` values that have an exact Sheetwrite aggregation. */
const AGGREGATION_BY_SUBTOTAL: ReadonlyMap<string, PivotAggregation> = new Map([
  ["sum", "SUM"],
  // OOXML `count` counts non-empty cells and `countNums` counts numbers.
  ["count", "COUNTA"],
  ["countNums", "COUNT"],
  ["average", "AVERAGE"],
  ["min", "MIN"],
  ["max", "MAX"],
  ["product", "PRODUCT"],
  ["stdDev", "STDEV"],
  ["stdDevp", "STDEVP"],
  ["var", "VAR"],
  ["varp", "VARP"],
]);
const SUBTOTAL_BY_AGGREGATION: ReadonlyMap<PivotAggregation, string> = new Map(
  [...AGGREGATION_BY_SUBTOTAL].map(([subtotal, aggregation]) => [aggregation, subtotal]),
);
/** Per-function subtotal flags of `CT_PivotField`; Sheetwrite has only the default subtotal. */
const CUSTOM_SUBTOTAL_FLAGS = [
  "sumSubtotal",
  "countASubtotal",
  "avgSubtotal",
  "maxSubtotal",
  "minSubtotal",
  "productSubtotal",
  "countSubtotal",
  "stdDevSubtotal",
  "stdDevPSubtotal",
  "varSubtotal",
  "varPSubtotal",
] as const;

/** OOXML `ST_PivotFilterType` of each Label Filters condition. */
const CAPTION_TYPES: Readonly<Record<PivotLabelOp, string>> = {
  eq: "captionEqual",
  neq: "captionNotEqual",
  beginsWith: "captionBeginsWith",
  notBeginsWith: "captionNotBeginsWith",
  endsWith: "captionEndsWith",
  notEndsWith: "captionNotEndsWith",
  contains: "captionContains",
  notContains: "captionNotContains",
  gt: "captionGreaterThan",
  gte: "captionGreaterThanOrEqual",
  lt: "captionLessThan",
  lte: "captionLessThanOrEqual",
  between: "captionBetween",
  notBetween: "captionNotBetween",
};

/** OOXML `ST_PivotFilterType` of each Value Filters comparison. */
const VALUE_TYPES: Readonly<Record<PivotValueOp, string>> = {
  eq: "valueEqual",
  neq: "valueNotEqual",
  gt: "valueGreaterThan",
  gte: "valueGreaterThanOrEqual",
  lt: "valueLessThan",
  lte: "valueLessThanOrEqual",
  between: "valueBetween",
  notBetween: "valueNotBetween",
};

/** OOXML `ST_PivotFilterType` of each Top 10 count. */
const TOP_TYPES: Readonly<Record<"items" | "percent" | "sum", string>> = {
  items: "count",
  percent: "percent",
  sum: "sum",
};

/** The `customFilter` operator of a comparison; equality needs none. */
const CUSTOM_OPERATORS: Readonly<Partial<Record<PivotLabelOp, string>>> = {
  neq: "notEqual",
  notBeginsWith: "notEqual",
  notEndsWith: "notEqual",
  notContains: "notEqual",
  gt: "greaterThan",
  gte: "greaterThanOrEqual",
  lt: "lessThan",
  lte: "lessThanOrEqual",
};

/** The wildcard pattern each text condition's `customFilter` holds. */
const CUSTOM_PATTERNS: Readonly<Partial<Record<PivotLabelOp, (text: string) => string>>> = {
  beginsWith: (text) => `${text}*`,
  notBeginsWith: (text) => `${text}*`,
  endsWith: (text) => `*${text}`,
  notEndsWith: (text) => `*${text}`,
  contains: (text) => `*${text}*`,
  notContains: (text) => `*${text}*`,
};

/** The key of `table` whose value is `type`, which reads a filter type back. */
function key_of<Key extends string>(
  table: Readonly<Record<Key, string>>,
  type: string,
): Key | undefined {
  return (Object.keys(table) as Key[]).find((key) => table[key] === type);
}

/** A filter operand as saved text: a number when the text is one, as the item it compares with. */
function operand_of(text: string | undefined): string | number {
  const value = decodeXstring(text ?? "");
  const number = Number(value);
  return value.trim() !== "" && Number.isFinite(number) ? number : value;
}

/** Ext URI of the x15 `pivotFilter` that marks a date filter as whole days ([MS-XLSX] 2.6.140). */
const PIVOT_FILTER_EXT = "{0605FD5F-26C8-4aeb-8148-2DB25E43C511}";

/**
 * The Label Filters, Value Filters and Date Filters › Between of a pivot
 * table's `filters` (ECMA-376 18.10.1.33): caption, value, Top 10 and
 * `dateBetween` filters, the last as a timeline sets it. Any other type is a
 * reason the pivot is not read.
 */
function read_condition_filters(table: XmlElement):
  | {
      labelFilters: PivotLabelFilter[];
      valueFilters: PivotValueFilter[];
      dateFilters: PivotDateFilter[];
    }
  | string {
  const label_filters: PivotLabelFilter[] = [];
  const value_filters: PivotValueFilter[] = [];
  const date_filters: PivotDateFilter[] = [];
  for (const filter of xmlChildren(xmlChild(table, "filters") ?? table, "filter")) {
    const field = Number(xmlAttribute(filter, "fld"));
    const type = xmlAttribute(filter, "type") ?? "";
    if (!Number.isInteger(field) || field < 0) return "its filter names no field";
    const label_op = key_of(CAPTION_TYPES, type);
    if (label_op) {
      const to = xmlAttribute(filter, "stringValue2");
      label_filters.push({
        field,
        op: label_op,
        value: operand_of(xmlAttribute(filter, "stringValue1")),
        ...(label_op === "between" || label_op === "notBetween" ? { to: operand_of(to) } : {}),
      });
      continue;
    }
    const value_field = Number(xmlAttribute(filter, "iMeasureFld") ?? 0);
    const column = xmlChild(xmlChild(filter, "autoFilter") ?? filter, "filterColumn");
    const numbers = xmlChildren(
      xmlChild(column ?? filter, "customFilters") ?? filter,
      "customFilter",
    ).map((custom) => Number(xmlAttribute(custom, "val")));
    const value_op = key_of(VALUE_TYPES, type);
    const by = key_of(TOP_TYPES, type);
    const top10 = column ? xmlChild(column, "top10") : undefined;
    if (type === "dateBetween") {
      const [start, end] = numbers.map(Math.floor);
      if (start === undefined || end === undefined || !(start <= end)) {
        return "its date filter has no range";
      }
      date_filters.push({ field, start, end });
      continue;
    }
    if (value_op && numbers.every(Number.isFinite) && numbers.length > 0) {
      const [value = 0, to] = numbers;
      value_filters.push({
        field,
        valueField: value_field,
        op: value_op,
        value,
        ...((value_op === "between" || value_op === "notBetween") && to !== undefined
          ? { to }
          : {}),
      });
    } else if (by && top10) {
      const count = Number(xmlAttribute(top10, "val"));
      if (!Number.isFinite(count)) return "its Top 10 filter has no count";
      const top = xmlAttribute(top10, "top") === "0" ? "bottom" : "top";
      value_filters.push({ field, valueField: value_field, top, count, by });
    } else {
      return `it uses the ${type} filter`;
    }
  }
  return { labelFilters: label_filters, valueFilters: value_filters, dateFilters: date_filters };
}

/**
 * The `filter` elements of `pivot`'s Label Filters and Value Filters, each
 * with the `autoFilter` Excel reads it from. `data_index` maps a value field
 * to its data field; a filter on a measure has none and is not written.
 * `cache_of` maps a field to its cache field.
 */
function condition_filters_xml(
  pivot: PivotDefinition,
  data_index: (value_field: number) => number | undefined,
  cache_of: (field: number) => number,
): string[] {
  const elements: string[] = [];
  const custom = (operator: string | undefined, value: string | number): string =>
    `<customFilter${operator ? ` operator="${operator}"` : ""} val="${escapeXml(encodeXstring(String(value)))}"/>`;
  const element = (field: number, type: string, attributes: string, inner: string): void => {
    elements.push(
      `<filter fld="${cache_of(field)}" type="${type}" evalOrder="-1" id="${elements.length + 1}"${attributes}><autoFilter ref="A1"><filterColumn colId="0">${inner}</filterColumn></autoFilter></filter>`,
    );
  };
  const range = (op: string, value: string | number, to: string | number): string =>
    op === "between"
      ? `<customFilters and="1">${custom("greaterThanOrEqual", value)}${custom("lessThanOrEqual", to)}</customFilters>`
      : `<customFilters>${custom("lessThan", value)}${custom("greaterThan", to)}</customFilters>`;

  for (const filter of pivot.labelFilters ?? []) {
    const text = (value: string | number): string => escapeXml(encodeXstring(String(value)));
    const to = filter.to ?? filter.value;
    const between = filter.op === "between" || filter.op === "notBetween";
    const pattern = CUSTOM_PATTERNS[filter.op];
    const inner = between
      ? range(filter.op, filter.value, to)
      : `<customFilters>${custom(CUSTOM_OPERATORS[filter.op], pattern ? pattern(String(filter.value)) : filter.value)}</customFilters>`;
    const values = ` stringValue1="${text(filter.value)}"${between ? ` stringValue2="${text(to)}"` : ""}`;
    element(filter.field, CAPTION_TYPES[filter.op], values, inner);
  }
  // Excel's timeline writes whole days: `lessThanOrEqual` keeps the end day's times.
  for (const filter of pivot.dateFilters ?? []) {
    elements.push(
      `<filter fld="${cache_of(filter.field)}" type="dateBetween" evalOrder="-1" id="${elements.length + 1}"><autoFilter ref="A1"><filterColumn colId="0"><customFilters and="1">${custom("greaterThanOrEqual", filter.start)}${custom("lessThanOrEqual", filter.end)}</customFilters></filterColumn></autoFilter><extLst><ext uri="${PIVOT_FILTER_EXT}" xmlns:x15="${X15_NS}"><x15:pivotFilter useWholeDay="1"/></ext></extLst></filter>`,
    );
  }
  for (const filter of pivot.valueFilters ?? []) {
    const data_field = data_index(filter.valueField);
    if (data_field === undefined) continue;
    const measure = ` iMeasureFld="${data_field}"`;
    if ("top" in filter) {
      const flags = `${filter.top === "bottom" ? ' top="0"' : ""}${filter.by === "percent" ? ' percent="1"' : ""}`;
      element(
        filter.field,
        TOP_TYPES[filter.by],
        measure,
        `<top10${flags} val="${filter.count}" filterVal="${filter.count}"/>`,
      );
      continue;
    }
    const between = filter.op === "between" || filter.op === "notBetween";
    const inner = between
      ? range(filter.op, filter.value, filter.to ?? filter.value)
      : `<customFilters>${custom(CUSTOM_OPERATORS[filter.op], filter.value)}</customFilters>`;
    element(filter.field, VALUE_TYPES[filter.op], measure, inner);
  }
  return elements;
}

/**
 * OOXML `ST_ShowDataAs` (ECMA-376 Part 1, 18.18.70) of each Show Values As
 * calculation; `x14` marks Excel 2010's, which `x14:dataField pivotShowAs`
 * holds instead ([MS-XLSX] CT_DataField and ST_PivotShowAs). `base` names
 * what the calculation reads: a base field, or a base field and base item.
 */
const SHOW_AS: Readonly<
  Record<PivotShowValuesAs, { type: string; x14?: true; base?: "field" | "item" }>
> = {
  percentOfGrandTotal: { type: "percentOfTotal" },
  percentOfColumnTotal: { type: "percentOfCol" },
  percentOfRowTotal: { type: "percentOfRow" },
  percentOf: { type: "percent", base: "item" },
  differenceFrom: { type: "difference", base: "item" },
  percentDifferenceFrom: { type: "percentDiff", base: "item" },
  runningTotalIn: { type: "runTotal", base: "field" },
  index: { type: "index" },
  percentOfParentRowTotal: { type: "percentOfParentRow", x14: true },
  percentOfParentColumnTotal: { type: "percentOfParentCol", x14: true },
  percentOfParentTotal: { type: "percentOfParent", x14: true, base: "field" },
  percentRunningTotalIn: { type: "percentOfRunningTotal", x14: true, base: "field" },
  rankSmallestToLargest: { type: "rankAscending", x14: true, base: "field" },
  rankLargestToSmallest: { type: "rankDescending", x14: true, base: "field" },
};
/** `baseItem` of Excel's (previous) and (next) ([MS-OE376] Part 4, 3.10.1.22). */
const PREVIOUS_ITEM = 1_048_828;
const NEXT_ITEM = 1_048_829;
/** The ext URI of `x14:dataField`. */
const DATA_FIELD_EXT = "{E15A36E0-9728-4e99-A89B-3F7291B0FE68}";
/** The ext URI of `x14:pivotCacheDefinition`. */
const PIVOT_CACHE_EXT = "{725AE2AE-9491-48be-B2B4-4EB974FC3084}";
/** The ext URIs of `x14:pivotTableDefinition` and `x14:pivotField` ([MS-XLSX] 2.2.4.5). */
const PIVOT_TABLE_EXT = "{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}";
const PIVOT_FIELD_EXT = "{2946ED86-A175-432a-8AC1-64E0C546D7DE}";
/**
 * The x14 `pivotCacheId` of the first cache Sheetwrite writes. Excel's ids
 * are its own choice; starting high keeps them apart from those of caches a
 * file keeps as opaque parts.
 */
const FIRST_PIVOT_CACHE_ID = 2_000_000_000;
const X14_NS = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const X15_NS = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/** Value of one `sharedItems` child, or undefined for errors and unreadable items. */
function shared_item_value(item: XmlElement): CellScalar | undefined {
  const text = xmlAttribute(item, "v");
  switch (xmlLocalName(item.name)) {
    case "s":
      return decodeXstring(text ?? "");
    case "n": {
      const number = Number(text);
      return text !== undefined && Number.isFinite(number) ? number : undefined;
    }
    case "b":
      return xmlBoolean(text);
    case "m":
      return null;
    case "d":
      // Cells hold 1900-system serials (the reader shifts 1904 dates), and so do filters.
      return isoDateSerial(text ?? "");
    default:
      return undefined;
  }
}

interface ResolvedReadSource {
  readonly source: PivotDefinition["source"];
  readonly width: number;
}

function read_source(cache: XmlElement, snapshot: WorkbookSnapshot): ResolvedReadSource | string {
  const cache_source = xmlChild(cache, "cacheSource");
  const type = cache_source ? xmlAttribute(cache_source, "type") : undefined;
  const worksheet = cache_source ? xmlChild(cache_source, "worksheetSource") : undefined;
  if (type !== "worksheet" || !worksheet) return "its data source is not a worksheet range";
  if (xmlAttribute(worksheet, "id") !== undefined) return "it reads another workbook";

  const name = xmlAttribute(worksheet, "name");
  if (name !== undefined) {
    const key = workbookTableNameKey(decodeXstring(name));
    for (const sheet of snapshot.sheets) {
      const table = sheet.tables?.find((candidate) => workbookTableNameKey(candidate.name) === key);
      if (table) return { source: { table: table.id }, width: table.columns.length };
    }
    const named = snapshot.workbook.namedRanges?.find(
      (candidate) => candidate.scope === undefined && workbookTableNameKey(candidate.name) === key,
    );
    if (named?.range === undefined)
      return "its source name is neither a table nor a workbook range";
    return {
      source: { range: structuredClone(named.range) },
      width: Math.abs(named.range.end.col - named.range.start.col) + 1,
    };
  }

  const rect = parseCellRect(xmlAttribute(worksheet, "ref") ?? "");
  const sheet_name = xmlAttribute(worksheet, "sheet");
  if (!rect || sheet_name === undefined) return "its source range is incomplete";
  const key = sheetNameKey(decodeXstring(sheet_name));
  const sheet = snapshot.sheets.find((candidate) => sheetNameKey(candidate.name) === key);
  if (!sheet) return "its source sheet is missing";
  return {
    source: {
      range: {
        sheet: sheet.id,
        start: { row: rect.r0, col: rect.c0 },
        end: { row: rect.r1, col: rect.c1 },
      },
    },
    width: rect.c1 - rect.c0 + 1,
  };
}

function field_list(table: XmlElement, collection: string, element: string, attribute: string) {
  return xmlChildren(xmlChild(table, collection) ?? table, element).map((field) =>
    Number(xmlAttribute(field, attribute)),
  );
}

/** `defaultSubtotal`, `compact` and `outline` default to true on a pivot field. */
function field_flag(field: XmlElement, name: string): boolean {
  const value = xmlAttribute(field, name);
  return value === undefined || xmlBoolean(value);
}

export interface ReadPivot {
  readonly pivot: PivotDefinition;
  /** The series of a PivotChart over it, in order; none for a pivot over Excel's data model. */
  readonly series?: ChartedPivot["series"];
  /** The pivot body from its anchor, as the producing application rendered it. */
  readonly body: CellRect;
  /** Cells the producing application rendered; after import, Sheetwrite's engine owns them. */
  readonly output: readonly CellRect[];
  /** The model measures of a pivot over the data model, which Excel's GETPIVOTDATA names. */
  readonly values?: readonly PivotFormulaValue[];
}

/** PivotTable Options' captions and the field headers switch of a pivot table. */
function table_captions(
  table: XmlElement,
): Pick<
  PivotDefinition,
  "emptyCellText" | "errorText" | "showFieldHeaders" | "rowHeaderCaption" | "columnHeaderCaption"
> {
  const text = (name: string): string | undefined => {
    const value = xmlAttribute(table, name);
    return value === undefined ? undefined : decodeXstring(value);
  };
  const missing = text("missingCaption");
  const error = text("errorCaption");
  const row_caption = text("rowHeaderCaption");
  const column_caption = text("colHeaderCaption");
  return {
    ...(missing !== undefined && field_flag(table, "showMissing")
      ? { emptyCellText: missing }
      : {}),
    ...(error !== undefined && xmlBoolean(xmlAttribute(table, "showError"))
      ? { errorText: error }
      : {}),
    ...(field_flag(table, "showHeaders") ? {} : { showFieldHeaders: false }),
    ...(row_caption !== undefined ? { rowHeaderCaption: row_caption } : {}),
    ...(column_caption !== undefined ? { columnHeaderCaption: column_caption } : {}),
  };
}

/**
 * The renamed items (`<item n>`) and collapsed items (`<item sd="0">`) of
 * axis fields, or why an item cannot be read.
 */
function item_settings(
  axis_fields: readonly number[],
  field_at: (field: number) => XmlElement | undefined,
  item_key: (field: number, x: string | undefined) => CellScalar | undefined,
  model_field: (field: number) => number,
): Pick<PivotDefinition, "itemNames" | "collapsed"> | string {
  const item_names: NonNullable<PivotDefinition["itemNames"]> = [];
  const collapsed: NonNullable<PivotDefinition["collapsed"]> = [];
  for (const field of axis_fields) {
    const pivot_field = field_at(field);
    if (!pivot_field) continue;
    const folded: CellScalar[] = [];
    for (const item of xmlChildren(xmlChild(pivot_field, "items") ?? pivot_field, "item")) {
      const name = xmlAttribute(item, "n");
      const is_folded = xmlAttribute(item, "sd") === "0";
      if (name === undefined && !is_folded) continue;
      const value = item_key(field, xmlAttribute(item, "x"));
      if (value === undefined) return "it names an item Sheetwrite cannot represent";
      if (name !== undefined) {
        item_names.push({ field: model_field(field), item: value, name: decodeXstring(name) });
      }
      if (is_folded) folded.push(value);
    }
    if (folded.length > 0) collapsed.push({ field: model_field(field), items: folded });
  }
  return {
    ...(item_names.length > 0 ? { itemNames: item_names } : {}),
    ...(collapsed.length > 0 ? { collapsed } : {}),
  };
}

/** What the cache fields of a pivot are in a definition. */
interface ReadFields {
  readonly groups: PivotFieldGroup[];
  readonly calculated: PivotCalculatedField[];
  /** The field each cache field is on an axis, in a filter or a sort; -1 for a calculated field. */
  readonly axis: number[];
  /** The field each cache field is in a value field: a grouped source field summarizes its own values. */
  readonly value: number[];
  /** The item keys of grouped cache fields by `groupItems` index; undefined when they differ from the grouping's. */
  readonly group_keys: Map<number, readonly CellScalar[] | undefined>;
}

/** The caption a grouped field takes when it has no name of its own (pivot_grouping.rs). */
function default_group_caption(group: PivotFieldGroup, header: string): string {
  if ("dates" in group) {
    const part = group.dates.by;
    return `${part.charAt(0).toUpperCase()}${part.slice(1)} (${header})`;
  }
  return "numbers" in group ? header : `${header}2`;
}

/**
 * The source, grouped and calculated fields of a cache (ECMA-376 Part 1,
 * 18.10.1.3 cacheField, 18.10.1.27 fieldGroup), or why they do not map to
 * a definition. The first `width` cache fields are the source's; a source
 * field with its own `rangePr` is a grouped field, as Excel's Group Field
 * makes it. Each later field is a grouping of a source field or a formula.
 */
function read_cache_fields(
  cache_fields: readonly XmlElement[],
  width: number,
): ReadFields | string {
  const fields: ReadFields = {
    groups: [],
    calculated: [],
    axis: [],
    value: [],
    group_keys: new Map(),
  };
  const name_of = (field: XmlElement | undefined) =>
    decodeXstring((field && xmlAttribute(field, "name")) ?? "");
  for (const [index, field] of cache_fields.entries()) {
    const formula = xmlAttribute(field, "formula");
    if ((xmlAttribute(field, "databaseField") !== "0") !== index < width) {
      return "its fields do not match its source";
    }
    if (formula !== undefined) {
      if (index < width) return "its fields do not match its source";
      fields.axis.push(-1);
      fields.value.push(PIVOT_CALCULATED_FIELD_BASE + fields.calculated.length);
      // Excel keeps the formula without the = its dialog shows.
      fields.calculated.push({ name: name_of(field), formula: `=${decodeXstring(formula)}` });
      continue;
    }
    const field_group = xmlChild(field, "fieldGroup");
    const range = field_group && xmlChild(field_group, "rangePr");
    const discrete = field_group && xmlChild(field_group, "discretePr");
    if (!field_group || (!range && !discrete)) {
      if (index >= width) return "it has a field that is neither grouped nor calculated";
      fields.axis.push(index);
      fields.value.push(index);
      continue;
    }
    const base = Number(xmlAttribute(field_group, "base") ?? index);
    if (!Number.isInteger(base) || base < 0 || base >= width || (index < width && base !== index)) {
      return "it groups a grouped field";
    }
    const header = name_of(cache_fields[base]);
    const labels = (xmlChild(field_group, "groupItems")?.children ?? []).map(shared_item_value);
    let group: PivotFieldGroup;
    let keys: readonly CellScalar[] | undefined;
    if (range) {
      const read = readRangePr(range);
      if (typeof read === "string") return read;
      group = { field: base, ...read.rule };
      // Only the keys are read, and they don't depend on how ranges are labelled.
      const items = rangeGroupItems(read.rule, read.start, read.end, false);
      keys = items?.length === labels.length ? items.map((item) => item.key) : undefined;
    } else {
      const base_items = (xmlChild(cache_fields[base] ?? field, "sharedItems")?.children ?? []).map(
        shared_item_value,
      );
      const members = xmlChildren(discrete ?? field, "x").map((x) => Number(xmlAttribute(x, "v")));
      if (index < width || labels.some((label) => label === undefined)) {
        return "its grouping holds an item Sheetwrite cannot represent";
      }
      const read = readItemGroups(members, labels as CellScalar[], base_items);
      if (typeof read === "string") return read;
      group = { field: base, items: read.groups };
      keys = read.keys;
    }
    // The writer numbers a default caption another field already has.
    const caption = name_of(field);
    const taken = new Set(
      cache_fields.slice(0, index).map((earlier) => workbookTableNameKey(name_of(earlier))),
    );
    if (caption !== unique_field_name(default_group_caption(group, header), taken)) {
      group.name = caption;
    }
    fields.axis.push(PIVOT_GROUP_FIELD_BASE + fields.groups.length);
    fields.value.push(index < width ? index : PIVOT_GROUP_FIELD_BASE + fields.groups.length);
    fields.group_keys.set(index, keys);
    fields.groups.push(group);
  }
  return fields;
}

/** The Excel 2010 element `name` in an element's `extLst` ([MS-XLSX] 2.2.4.5), if it has one. */
function x14_extension(element: XmlElement, name: string): XmlElement | undefined {
  for (const ext of xmlChildren(xmlChild(element, "extLst") ?? element, "ext")) {
    const found = xmlChild(ext, name);
    if (found) return found;
  }
  return undefined;
}

/**
 * Excel's Show Values As of a data field (`showDataAs`, or Excel 2010's in
 * its `x14:dataField`), undefined for No Calculation, or why it cannot be
 * read. `item_at` reads the key of a field's item by its position.
 */
function read_show_values(
  data: XmlElement,
  fields: ReadFields,
  item_at: (field: number, position: number) => CellScalar | undefined,
): PivotShowValues | undefined | string {
  const x14 = x14_extension(data, "dataField");
  const type =
    (x14 && xmlAttribute(x14, "pivotShowAs")) ?? xmlAttribute(data, "showDataAs") ?? "normal";
  if (type === "normal") return undefined;
  const calculation = (Object.keys(SHOW_AS) as PivotShowValuesAs[]).find(
    (key) => SHOW_AS[key].type === type,
  );
  if (!calculation) return `it shows values as ${type}`;
  const show: PivotShowValues = { calculation };
  const base = SHOW_AS[calculation].base;
  if (base === undefined) return show;
  const base_field = Number(xmlAttribute(data, "baseField") ?? 0);
  const field = fields.axis[base_field];
  if (field === undefined || field < 0) return "it shows values against a missing base field";
  show.baseField = field;
  if (base === "field") return show;
  const base_item = Number(xmlAttribute(data, "baseItem") ?? 0);
  if (base_item === PREVIOUS_ITEM) show.baseItem = "previous";
  else if (base_item === NEXT_ITEM) show.baseItem = "next";
  else {
    const item = item_at(base_field, base_item);
    if (item === undefined) return "it shows values against a missing base item";
    show.baseItem = { item };
  }
  return show;
}

/**
 * The sort by value of an `autoSortScope` (ECMA-376 Part 1, 18.10.1.6): the
 * data field its `pivotArea` names, and the items of the other axis's
 * fields, outer first, that it names. `other` lists those fields.
 */
function read_sort_scope(
  scope: XmlElement,
  other: readonly number[],
  item_at: (field: number, position: number) => CellScalar | undefined,
): NonNullable<PivotSort["byValue"]> | string {
  const area = xmlChild(scope, "pivotArea") ?? scope;
  const path = new Map<number, CellScalar>();
  let value: number | undefined;
  for (const reference of xmlChildren(xmlChild(area, "references") ?? area, "reference")) {
    const field = xmlAttribute(reference, "field");
    const position = Number(xmlAttribute(xmlChild(reference, "x") ?? reference, "v"));
    if (field === VALUES_REFERENCE || field === String(VALUES_FIELD)) {
      value = position;
      continue;
    }
    const item = item_at(Number(field), position);
    if (item === undefined || !other.includes(Number(field))) {
      return "it sorts by the values of an item Sheetwrite cannot find";
    }
    path.set(Number(field), item);
  }
  if (value === undefined || !Number.isInteger(value)) return "it sorts by an unnamed value";
  const column: CellScalar[] = [];
  for (const field of other) {
    if (!path.has(field)) break;
    column.push(path.get(field) ?? null);
  }
  if (column.length !== path.size) return "it sorts by the values of an incomplete item path";
  return column.length > 0 ? { value, column } : { value };
}

/**
 * Map one pivot table and its cache to a definition, or return why it cannot
 * be mapped exactly. The caller assigns the id.
 */
function pivot_from_xml(
  table: XmlElement,
  cache: XmlElement,
  snapshot: WorkbookSnapshot,
  number_format: (numFmtId: number) => string | undefined,
): ReadPivot | string {
  const name = decodeXstring(xmlAttribute(table, "name") ?? "");
  if (!name) return "it has no name";
  const resolved = read_source(cache, snapshot);
  if (typeof resolved === "string") return resolved;
  const { source, width } = resolved;

  const cache_fields = xmlChildren(xmlChild(cache, "cacheFields") ?? cache, "cacheField");
  const pivot_fields = xmlChildren(xmlChild(table, "pivotFields") ?? table, "pivotField");
  if (cache_fields.length < width || pivot_fields.length !== cache_fields.length) {
    return "its fields do not match its source";
  }
  const fields = read_cache_fields(cache_fields, width);
  if (typeof fields === "string") return fields;
  const condition_filters = read_condition_filters(table);
  if (typeof condition_filters === "string") return condition_filters;

  // Σ Values is the field -2 of the rows (`dataOnRows`) or the columns, at
  // its position among them.
  const row_fields = field_list(table, "rowFields", "field", "x");
  const column_fields = field_list(table, "colFields", "field", "x");
  const values_on_rows = row_fields.includes(VALUES_FIELD);
  const values_at = (values_on_rows ? row_fields : column_fields).indexOf(VALUES_FIELD);
  const rows = row_fields.filter((field) => field !== VALUES_FIELD);
  const columns = column_fields.filter((field) => field !== VALUES_FIELD);
  const values_axis = values_on_rows ? rows : columns;
  const values_position = values_at >= 0 && values_at < values_axis.length ? values_at : undefined;
  const page_elements = xmlChildren(xmlChild(table, "pageFields") ?? table, "pageField");
  const pages = page_elements.map((page) => Number(xmlAttribute(page, "fld")));
  const data_elements = xmlChildren(xmlChild(table, "dataFields") ?? table, "dataField");
  const value_fields = data_elements.map((data) => Number(xmlAttribute(data, "fld")));
  const field_at = (field: number): XmlElement | undefined =>
    Number.isInteger(field) ? pivot_fields[field] : undefined;
  if ([...rows, ...columns, ...pages, ...value_fields].some((field) => !field_at(field))) {
    return "it names a field outside its source";
  }
  if ([...rows, ...columns, ...pages].some((field) => (fields.axis[field] ?? -1) < 0)) {
    return "it places a calculated field outside its values";
  }
  // A pivot item points into its grouped field's group items or its cache field's shared items.
  const item_key = (field: number, x: string | undefined): CellScalar | undefined => {
    const index = Number(x);
    if (fields.group_keys.has(field)) return fields.group_keys.get(field)?.[index];
    const shared = xmlChild(cache_fields[field] ?? table, "sharedItems")?.children[index];
    return shared ? shared_item_value(shared) : undefined;
  };
  const item_at = (field: number, position: number): CellScalar | undefined => {
    const pivot_field = field_at(field);
    const items = pivot_field
      ? xmlChildren(xmlChild(pivot_field, "items") ?? pivot_field, "item").filter(
          (item) => xmlAttribute(item, "t") === undefined,
        )
      : [];
    const item = items[position];
    return item ? item_key(field, xmlAttribute(item, "x")) : undefined;
  };
  const model_field = (field: number) => fields.axis[field] ?? field;

  const values: PivotValueField[] = [];
  const taken_captions = new Set<string>();
  for (const [index, data] of data_elements.entries()) {
    const show = read_show_values(data, fields, item_at);
    if (typeof show === "string") return show;
    const subtotal = xmlAttribute(data, "subtotal") ?? "sum";
    const aggregation = AGGREGATION_BY_SUBTOTAL.get(subtotal);
    if (!aggregation) return `it uses the ${subtotal} summary`;
    const caption = decodeXstring(xmlAttribute(data, "name") ?? "");
    const format_id = xmlAttribute(data, "numFmtId");
    const format = format_id === undefined ? undefined : number_format(Number(format_id));
    const cache_field = value_fields[index] ?? 0;
    // Excel names every value field: its default caption, with its position
    // after it when an earlier field has that name ("Sum of Units2"). Such a
    // name is no name of its own, so the caption follows the summary.
    const field_name = decodeXstring(
      xmlAttribute(cache_fields[cache_field] ?? table, "name") ?? "",
    );
    const default_caption = pivotValueCaption(aggregation, field_name);
    const numbered = taken_captions.has(default_caption.toLowerCase())
      ? `${default_caption}${index + 1}`
      : default_caption;
    taken_captions.add(caption.toLowerCase());
    const named = caption !== "" && caption !== numbered;
    const value: PivotValueField = {
      field: fields.value[cache_field] ?? 0,
      aggregation,
      ...(named ? { name: caption } : {}),
      ...(show ? { showValuesAs: show } : {}),
    };
    // A share's 0.00% is the format it takes anyway, so it stays implied.
    if (format !== undefined && format !== pivotValueNumberFormat(value)) {
      value.numberFormat = format;
    }
    values.push(value);
  }

  const axis_fields = [...rows, ...columns];
  for (const field of [...axis_fields, ...pages]) {
    const pivot_field = field_at(field);
    // showAll defaults to true and keeps cache items with no source data.
    // Definitions group only current source rows and cannot retain those items.
    if (pivot_field && field_flag(pivot_field, "showAll")) {
      return "it shows items with no source data";
    }
  }
  for (const field of axis_fields) {
    const pivot_field = field_at(field);
    if (
      pivot_field &&
      CUSTOM_SUBTOTAL_FLAGS.some((flag) => xmlBoolean(xmlAttribute(pivot_field, flag)))
    ) {
      return "it uses custom subtotals";
    }
  }

  const filters: PivotFilter[] = [];
  const selected_page_items = new Map(
    page_elements.map((page, index) => [pages[index], xmlAttribute(page, "item")] as const),
  );
  for (const field of [...new Set([...axis_fields, ...pages])].sort(
    (left, right) => model_field(left) - model_field(right),
  )) {
    const pivot_field = field_at(field);
    if (!pivot_field) return "it names a field outside its source";
    const items = xmlChildren(xmlChild(pivot_field, "items") ?? pivot_field, "item");
    if (items.some((item) => (xmlAttribute(item, "t") ?? "default") !== "default")) {
      return "it uses custom subtotals";
    }
    const selected = selected_page_items.get(field);
    // A report filter at "(All)" stays in the Filters area: it keeps every
    // cached item. `kept` is null then.
    let kept: XmlElement[] | null;
    if (selected !== undefined) {
      const item = items[Number(selected)];
      if (!item || xmlAttribute(item, "t") !== undefined)
        return "its page filter names a missing item";
      kept = [item];
    } else {
      const data_items = items.filter((item) => xmlAttribute(item, "t") === undefined);
      const hides = data_items.some((item) => xmlBoolean(xmlAttribute(item, "h")));
      if (!hides && !pages.includes(field)) continue;
      kept = hides ? data_items.filter((item) => !xmlBoolean(xmlAttribute(item, "h"))) : null;
    }
    const keep: CellScalar[] = [];
    for (const item of kept ?? items.filter((entry) => xmlAttribute(entry, "t") === undefined)) {
      const value = item_key(field, xmlAttribute(item, "x"));
      if (value === undefined) return "its filter keeps an item Sheetwrite cannot represent";
      keep.push(value);
    }
    if (keep.length === 0) return "it filters out every value";
    filters.push({ field: model_field(field), values: sortScalars(keep) });
  }

  const sort: PivotSort[] = [];
  const manual_orders = new Map<number, CellScalar[]>();
  for (const [axis, axis_fields_of, other] of [
    ["rows", rows, columns],
    ["columns", columns, rows],
  ] as const) {
    for (const field of axis_fields_of) {
      const pivot_field = field_at(field);
      if (!pivot_field) continue;
      const sort_type = xmlAttribute(pivot_field, "sortType");
      const scope = xmlChild(pivot_field, "autoSortScope");
      if (scope) {
        const by_value = read_sort_scope(scope, other, item_at);
        if (typeof by_value === "string") return by_value;
        const descending = sort_type === "descending";
        sort.push({ axis, field: model_field(field), descending, byValue: by_value });
      } else if (sort_type === "descending") {
        sort.push({ axis, field: model_field(field), descending: true });
      } else if (sort_type === undefined || sort_type === "manual") {
        // Excel's manual order is the order of the field's items; one that
        // agrees with the ascending default needs no item order.
        const items = xmlChildren(xmlChild(pivot_field, "items") ?? pivot_field, "item").filter(
          (item) => xmlAttribute(item, "t") === undefined,
        );
        const keys: CellScalar[] = [];
        for (const item of items) {
          const key = item_key(field, xmlAttribute(item, "x"));
          if (key === undefined) return "its item order names an item it does not have";
          keys.push(key);
        }
        const ascending = sortScalars(keys);
        if (keys.some((key, index) => key !== ascending[index])) manual_orders.set(field, keys);
      }
    }
  }

  // Subtotals of an axis's innermost field never show, so only outer fields
  // decide; settings shared by all of them become the pivot's own.
  const outer_fields = [...rows.slice(0, -1), ...columns.slice(0, -1)];
  const subtotal_fields = outer_fields.length > 0 ? outer_fields : axis_fields;
  const flag_of = (field: number, flag: string): boolean => {
    const pivot_field = field_at(field);
    return pivot_field === undefined || field_flag(pivot_field, flag);
  };
  const hidden_subtotals = subtotal_fields.filter((field) => !flag_of(field, "defaultSubtotal"));
  const bottom_subtotals = outer_fields.filter((field) => !flag_of(field, "subtotalTop"));
  const all_hidden =
    hidden_subtotals.length > 0 && hidden_subtotals.length === subtotal_fields.length;
  const all_bottom = bottom_subtotals.length > 0 && bottom_subtotals.length === outer_fields.length;
  // A row field's form: compact (with outline), outline alone, or tabular.
  const forms = rows.map((field): PivotLayout => {
    if (!flag_of(field, "outline")) return "tabular";
    return flag_of(field, "compact") ? "compact" : "outline";
  });
  const layout = forms[0] ?? "compact";

  const settings = new Map<number, PivotFieldSettings>();
  const setting = (field: number): PivotFieldSettings => {
    let entry = settings.get(field);
    if (!entry) {
      entry = { field: model_field(field) };
      settings.set(field, entry);
    }
    return entry;
  };
  if (!all_hidden) for (const field of hidden_subtotals) setting(field).subtotals = "none";
  if (!all_bottom) for (const field of bottom_subtotals) setting(field).subtotalsAtTop = false;
  for (const [index, field] of rows.entries()) {
    if (forms[index] !== layout) setting(field).layout = forms[index];
  }
  // Design's Blank Rows and Repeat All Item Labels are the pivot's own when
  // every row field has them; a field that differs has its own setting.
  const has_blank_row = (field: number) =>
    xmlBoolean(xmlAttribute(field_at(field) ?? table, "insertBlankRow"));
  const blank_rows = rows.length > 0 && rows.every(has_blank_row);
  const table_x14 = x14_extension(table, "pivotTableDefinition");
  const repeat_labels = xmlBoolean(table_x14 && xmlAttribute(table_x14, "fillDownLabelsDefault"));
  for (const field of [...axis_fields, ...pages]) {
    const pivot_field = field_at(field);
    if (!pivot_field) continue;
    const caption = xmlAttribute(pivot_field, "name");
    if (caption !== undefined) setting(field).name = decodeXstring(caption);
    const field_x14 = x14_extension(pivot_field, "pivotField");
    const fill_down = field_x14 && xmlAttribute(field_x14, "fillDownLabels");
    if (fill_down !== undefined && xmlBoolean(fill_down) !== repeat_labels) {
      setting(field).repeatLabels = xmlBoolean(fill_down);
    }
    if (has_blank_row(field) !== (blank_rows && rows.includes(field))) {
      setting(field).blankRowAfter = has_blank_row(field);
    }
    if (xmlBoolean(xmlAttribute(pivot_field, "insertPageBreak"))) {
      setting(field).pageBreakAfter = true;
    }
  }
  for (const [field, order] of manual_orders) setting(field).itemOrder = order;
  // Field Settings in axis order: rows, columns, then report filters.
  const field_settings = [...new Set([...axis_fields, ...pages])].flatMap(
    (field) => settings.get(field) ?? [],
  );
  const items = item_settings(axis_fields, field_at, item_key, model_field);
  if (typeof items === "string") return items;

  const location = xmlChild(table, "location");
  const body = location ? parseCellRect(xmlAttribute(location, "ref") ?? "") : undefined;
  if (!location || !body) return "its location is missing";
  const output: CellRect[] = [body];
  // Sheetwrite writes a one-cell location and no page filter cells; only a
  // rendered pivot (a larger location) owns the page filter area above it.
  const page_rows = Number(xmlAttribute(location, "rowPageCount") ?? 0);
  const page_columns = Number(xmlAttribute(location, "colPageCount") ?? 1);
  const rendered = body.r1 > body.r0 || body.c1 > body.c0;
  if (rendered && pages.length > 0 && Number.isSafeInteger(page_rows) && page_rows > 0) {
    const r1 = body.r0 - PAGE_FILTER_GAP_ROWS - 1;
    if (r1 >= 0 && Number.isSafeInteger(page_columns) && page_columns > 0) {
      output.push({
        r0: Math.max(0, r1 - page_rows + 1),
        c0: body.c0,
        r1,
        c1: body.c0 + PAGE_FILTER_COLUMN_WIDTH * page_columns - PAGE_FILTER_SEPARATOR - 1,
      });
    }
  }
  // Sheetwrite's anchor is the top of its output: the report filter rows
  // and the blank row below them come first.
  const above = pages.length > 0 ? pages.length + PAGE_FILTER_GAP_ROWS : 0;
  const anchor_row = body.r0 >= above ? body.r0 - above : body.r0;

  const row_grand_totals = xmlAttribute(table, "rowGrandTotals");
  const col_grand_totals = xmlAttribute(table, "colGrandTotals");
  // OOXML's defaults: useAutoFormatting off, preserveFormatting on.
  const autofits = xmlBoolean(xmlAttribute(table, "useAutoFormatting") ?? "0");
  const preserves = xmlBoolean(xmlAttribute(table, "preserveFormatting") ?? "1");
  const enable_drill = xmlAttribute(table, "enableDrill");
  const show_drill = xmlAttribute(table, "showDrill");
  return {
    pivot: {
      id: "",
      name,
      source,
      anchor: { row: anchor_row, col: body.c0 },
      rows: rows.map(model_field),
      columns: columns.map(model_field),
      values,
      ...(filters.length > 0 ? { filters } : {}),
      ...(condition_filters.labelFilters.length > 0
        ? {
            labelFilters: condition_filters.labelFilters.map((filter) => ({
              ...filter,
              field: model_field(filter.field),
            })),
          }
        : {}),
      ...(condition_filters.valueFilters.length > 0
        ? {
            valueFilters: condition_filters.valueFilters.map((filter) => ({
              ...filter,
              field: model_field(filter.field),
            })),
          }
        : {}),
      ...(condition_filters.dateFilters.length > 0
        ? {
            dateFilters: condition_filters.dateFilters.map((filter) => ({
              ...filter,
              field: model_field(filter.field),
            })),
          }
        : {}),
      ...(sort.length > 0 ? { sort } : {}),
      ...(fields.groups.length > 0 ? { groups: fields.groups } : {}),
      ...(fields.calculated.length > 0 ? { calculatedFields: fields.calculated } : {}),
      // Excel writes the bottom Grand Total row as rowGrandTotals, the right column as colGrandTotals.
      ...(row_grand_totals !== undefined && !xmlBoolean(row_grand_totals)
        ? { rowTotals: false }
        : {}),
      ...(col_grand_totals !== undefined && !xmlBoolean(col_grand_totals)
        ? { columnTotals: false }
        : {}),
      ...(all_hidden ? { subtotals: false } : all_bottom ? { subtotals: "bottom" as const } : {}),
      ...(layout !== "compact" ? { layout } : {}),
      ...(repeat_labels ? { repeatLabels: true } : {}),
      ...(blank_rows ? { blankRows: true } : {}),
      ...(field_settings.length > 0 ? { fields: field_settings } : {}),
      ...(values_on_rows ? { valuesOnRows: true } : {}),
      ...(values_position !== undefined && values_position < values_axis.length
        ? { valuesPosition: values_position }
        : {}),
      ...table_captions(table),
      ...items,
      ...(enable_drill !== undefined && !xmlBoolean(enable_drill)
        ? { enableShowDetails: false }
        : {}),
      ...(show_drill !== undefined && !xmlBoolean(show_drill) ? { showExpandButtons: false } : {}),
      ...pivotStyle(xmlChild(table, "pivotTableStyleInfo")),
      ...(autofits ? {} : { autofitColumns: false }),
      ...(preserves ? {} : { preserveFormatting: false }),
    },
    body,
    output,
    series: readPivotSeries(table, column_fields, item_at),
  };
}

/** Whether a cache reads an external source, as a pivot over the data model does. */
function is_model_cache(cache: XmlElement): boolean {
  return xmlAttribute(xmlChild(cache, "cacheSource") ?? cache, "type") === "external";
}

/**
 * An imported pivot over the data model as GETPIVOTDATA names it: its
 * output cells, its values and its row and column fields by table and column name.
 */
function formula_target(
  snapshot: WorkbookSnapshot,
  sheet: SheetSnapshot,
  pivot: PivotDefinition,
  output: readonly CellRect[],
  values: readonly PivotFormulaValue[],
): PivotFormulaTarget {
  const fields = "model" in pivot.source ? pivot.source.model.fields : [];
  const tables = snapshot.sheets.flatMap((candidate) => candidate.tables ?? []);
  return {
    sheet: sheet.name,
    rows: [Math.min(...output.map((rect) => rect.r0)), Math.max(...output.map((rect) => rect.r1))],
    columns: [
      Math.min(...output.map((rect) => rect.c0)),
      Math.max(...output.map((rect) => rect.c1)),
    ],
    values,
    fields: [...pivot.rows, ...pivot.columns].flatMap((index) => {
      const field = fields[index];
      const table = tables.find((candidate) => candidate.id === field?.table);
      const column = table?.columns.find((candidate) => candidate.id === field?.column);
      return table && column ? [{ table: table.name, column: column.name }] : [];
    }),
  };
}

/** Excel's default PivotTable style, which a pivot without `style` takes. */
const DEFAULT_PIVOT_STYLE = "PivotStyleLight16";

/**
 * The `style` of a pivot from its `pivotTableStyleInfo`; none for Excel's
 * default style with its default options, which a definition leaves out.
 * The options are OOXML booleans without a default, so an absent one is off.
 */
export function pivotStyle(info: XmlElement | undefined): { style?: PivotStyle } {
  if (!info) return { style: {} };
  const name = xmlAttribute(info, "name");
  const style: PivotStyle = name ? { name: decodeXstring(name) } : {};
  if (!xmlBoolean(xmlAttribute(info, "showRowHeaders"))) style.rowHeaders = false;
  if (!xmlBoolean(xmlAttribute(info, "showColHeaders"))) style.columnHeaders = false;
  if (xmlBoolean(xmlAttribute(info, "showRowStripes"))) style.bandedRows = true;
  if (xmlBoolean(xmlAttribute(info, "showColStripes"))) style.bandedColumns = true;
  const is_default = style.name === DEFAULT_PIVOT_STYLE && Object.keys(style).length === 1;
  return is_default ? {} : { style };
}

/** Parse a pivot part, or return undefined when it is missing or malformed. */
async function read_pivot_xml(
  package_file: OpcPackage,
  part: string,
  root: string,
  context: XlsxCodecContext,
): Promise<XmlElement | undefined> {
  if (!package_file.archive.has(part)) return undefined;
  let parsed: XmlElement;
  try {
    parsed = parseXml(await package_file.readBytes(part), part, context);
  } catch (error) {
    // A malformed pivot part only stops that pivot from being modelled; the
    // caller reports it. Resource limits and aborts still fail the import.
    if (error instanceof TypeError && !isAbort(context, error)) return undefined;
    throw error;
  }
  return xmlLocalName(parsed.name) === root ? parsed : undefined;
}

function drop_output_cells(sheet: SheetSnapshot, rects: readonly CellRect[]): void {
  for (const block of sheet.cells) {
    block.cells = block.cells.filter((cell) => {
      const row = block.startRow + cell.rowOffset;
      const col = block.startCol + cell.colOffset;
      return !rects.some(
        (rect) => row >= rect.r0 && row <= rect.r1 && col >= rect.c0 && col <= rect.c1,
      );
    });
  }
}

/**
 * The literal values the producing application rendered in `body`, row-major,
 * as `savedOutput`. Undefined when the body holds no value (a one-cell
 * location that only names the anchor) or more cells than a pivot may hold.
 */
function rendered_output(
  sheet: SheetSnapshot,
  body: CellRect,
): PivotDefinition["savedOutput"] | undefined {
  const rows = body.r1 - body.r0 + 1;
  const cols = body.c1 - body.c0 + 1;
  if (rows * cols > MAX_SAVED_OUTPUT_CELLS) return undefined;

  let cells: CellScalar[] | undefined;
  for (const block of sheet.cells) {
    for (const cell of block.cells) {
      const row = block.startRow + cell.rowOffset;
      const col = block.startCol + cell.colOffset;
      if (row < body.r0 || row > body.r1 || col < body.c0 || col > body.c1) continue;
      if (cell.value.kind !== "literal" || cell.value.value === null) continue;
      cells ??= Array.from({ length: rows * cols }, (): CellScalar => null);
      cells[(row - body.r0) * cols + col - body.c0] = cell.value.value;
    }
  }
  return cells ? { rows, cols, cells } : undefined;
}

function source_exists(snapshot: WorkbookSnapshot, pivot: PivotDefinition): boolean {
  const { source } = pivot;
  if ("range" in source) {
    return snapshot.sheets.some((sheet) => sheet.id === source.range.sheet);
  }

  const id = "model" in source ? source.model.table : source.table;
  if (snapshot.sheets.some((sheet) => sheet.tables?.some((table) => table.id === id))) return true;

  const stored = snapshot.workbook.dataModel?.storedTables ?? [];
  return "model" in source && stored.some((table) => table.id === id);
}

/**
 * Marks the pivots of a dashboard whose source is no longer in the file. They stay, because the
 * dashboard has a place for each and the file holds no cells to show instead.
 */
function mark_missing_sources(
  snapshot: WorkbookSnapshot,
  dashboard: SheetSnapshot,
  context: XlsxCodecContext,
): void {
  for (const pivot of dashboard.pivots ?? []) {
    if (pivot.source.invalid || source_exists(snapshot, pivot)) continue;

    pivot.source = { ...pivot.source, invalid: true };
    emitWarning(context, {
      code: "unsupported-feature",
      message: `The dashboard's pivot table ${pivot.name} shows #REF! because its source is not in the file`,
      sheet: dashboard.name,
    });
  }
}

/** What the reader knows about the imported workbook when it maps pivots. */
export interface PivotReadInput {
  readonly snapshot: WorkbookSnapshot;
  /** `sheetParts[i]` is the worksheet part of `snapshot.sheets[i]`. */
  readonly sheetParts: readonly string[];
  readonly metadata: WorkbookSnapshot | null;
  /** Grows a sheet so a reference past its last cell stays inside it. */
  extendSheet(sheet: SheetSnapshot, row: number, col: number): void;
  /** The format code of a `numFmtId` in `styles.xml`, or undefined for General. */
  numberFormat(numFmtId: number): string | undefined;
  /** `sheetIds[i]` is the `sheetId` of `snapshot.sheets[i]`, which slicer caches name. */
  readonly sheetIds: readonly string[];
  /** Excel's data model tables, when the file has Excel's data model. */
  readonly modelTables: ExcelModelTables | undefined;
}

/** An imported PivotTable part that became a pivot definition. */
export interface ReadPivotTable extends ChartedPivot {
  /** Its pivot cache definition, whose cache fields slicers and timelines name. */
  readonly cache: XmlElement;
}

/** What {@link readPivots} models. */
export interface PivotReadResult {
  /** The pivot parts the snapshot now models, which opaque preservation must skip. */
  readonly modelled: ReadonlySet<string>;
  /** Each modelled PivotTable part, by part name. */
  readonly tables: ReadonlyMap<string, ReadPivotTable>;
}

/**
 * Map the native pivot tables of each sheet onto `sheet.pivots` and return the
 * pivot parts the snapshot now models and the pivot each table part became.
 * Sidecar metadata restores ids, and pivots the writer could not emit natively.
 */
export async function readPivots(
  packageFile: OpcPackage,
  {
    snapshot,
    sheetParts,
    metadata,
    extendSheet,
    numberFormat,
    sheetIds,
    modelTables,
  }: PivotReadInput,
  context: XlsxCodecContext,
): Promise<PivotReadResult> {
  // Only workbooks with pivots over the data model load the module that reads them.
  let model_reader: Promise<ModelPivotReader> | undefined;
  const read_model_pivot = (
    table: XmlElement,
    cache: XmlElement,
    sheet: number,
    saved: readonly PivotDefinition[],
    matched: ReadonlySet<PivotDefinition>,
  ): Promise<ReadPivot | string> => {
    model_reader ??= import("./model/model-pivot-read.js").then(({ modelPivotReader: reader }) =>
      reader({ packageFile, snapshot, modelTables, sheetIds }, context),
    );
    return model_reader.then((reader) => reader.read(table, cache, sheet, saved, matched));
  };
  const modelled = new Set<string>();
  const tables = new Map<string, ReadPivotTable>();
  const caches = new Map<string, XmlElement | undefined>();
  const cache_users = new Map<string, { tables: number; modelled: number }>();
  const used_ids = new Set<string>();
  const formula_targets: PivotFormulaTarget[] = [];

  for (const [order, sheet] of snapshot.sheets.entries()) {
    // A dashboard's pivots come from metadata, and its worksheet has no native pivot.
    if (sheet.kind === "dashboard") {
      mark_missing_sources(snapshot, sheet, context);
      continue;
    }
    const sheet_part = sheetParts[order];
    const meta_pivots =
      metadata?.sheets.find((candidate) => candidate.id === sheet.id)?.pivots ?? [];
    if (sheet_part === undefined) continue;
    const matched = new Set<PivotDefinition>();
    const pivots: PivotDefinition[] = [];
    const output: CellRect[] = [];

    for (const relationship of packageFile.relationships(sheet_part)) {
      if (relationship.external || !relationshipTypeMatches(relationship.type, "pivotTable")) {
        continue;
      }
      checkAbort(context);
      const table_part = relationship.target;
      const cache_part = packageFile
        .relationships(table_part)
        .find(
          (candidate) =>
            !candidate.external && relationshipTypeMatches(candidate.type, "pivotCacheDefinition"),
        )?.target;
      let read: ReadPivot | string = "its pivot cache is missing";
      if (cache_part !== undefined) {
        const users = cache_users.get(cache_part) ?? { tables: 0, modelled: 0 };
        users.tables += 1;
        cache_users.set(cache_part, users);
        if (!caches.has(cache_part)) {
          caches.set(
            cache_part,
            await read_pivot_xml(packageFile, cache_part, "pivotCacheDefinition", context),
          );
        }
        const cache = caches.get(cache_part);
        const table = await read_pivot_xml(
          packageFile,
          table_part,
          "pivotTableDefinition",
          context,
        );
        read =
          table && cache
            ? is_model_cache(cache)
              ? await read_model_pivot(table, cache, order, meta_pivots, matched)
              : pivot_from_xml(table, cache, snapshot, numberFormat)
            : "its XML could not be read";
        if (typeof read !== "string" && !source_exists(snapshot, read.pivot)) {
          read = "its source is not in the file";
        }
        if (typeof read !== "string") users.modelled += 1;
      }
      if (typeof read === "string") {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `Pivot table ${table_part} was not imported as a pivot definition because ${read}; it is kept as an opaque part until an edit changes cell values`,
          sheet: sheet.name,
          part: table_part,
        });
        continue;
      }
      modelled.add(table_part);
      const meta = meta_pivots.find(
        (candidate) => !matched.has(candidate) && candidate.name === read.pivot.name,
      );
      if (meta) matched.add(meta);
      // The writer keeps saved output in metadata only when a source blocked
      // it; the native location then names just the anchor. A larger location
      // means another application rendered fresh output, which wins.
      const is_anchor_only = read.body.r0 === read.body.r1 && read.body.c0 === read.body.c1;
      const kept_output = is_anchor_only ? meta?.savedOutput : undefined;
      // Saved output runs from the anchor, so it holds the report filter
      // rows Excel rendered above the body.
      const from_anchor = { ...read.body, r0: read.pivot.anchor.row };
      const saved_output = kept_output ?? rendered_output(sheet, from_anchor);
      if (saved_output) {
        extendSheet(
          sheet,
          read.pivot.anchor.row + saved_output.rows - 1,
          read.pivot.anchor.col + saved_output.cols - 1,
        );
      }
      const imported: PivotDefinition = {
        ...read.pivot,
        id: meta?.id ?? `xlsx-pivot-${order + 1}-${pivots.length + 1}`,
        ...(saved_output ? { savedOutput: saved_output } : {}),
      };
      pivots.push(imported);
      if (read.values) {
        formula_targets.push(formula_target(snapshot, sheet, imported, read.output, read.values));
      }
      const cache = cache_part === undefined ? undefined : caches.get(cache_part);
      // The ID loop below renames `imported` in place, so the entry sees its final ID.
      const series = read.series ?? [];
      if (cache) tables.set(table_part, { sheet: sheet.name, pivot: imported, series, cache });
      // Kept output is blocked by the anchor cell, which is user data.
      if (!kept_output) output.push(...read.output);
    }

    // A natively writable pivot missing from the file was deleted in another
    // application; only pivots the writer kept in metadata come back from it.
    for (const meta of meta_pivots) {
      if (matched.has(meta) || native_write_blocker(snapshot, meta, context) === undefined)
        continue;
      // A model pivot written natively has no saved output in metadata; missing
      // from the file, it was deleted in another application.
      if ("model" in meta.source && meta.savedOutput === undefined) continue;
      if (!meta.source.invalid && !source_exists(snapshot, meta)) {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `Pivot table ${meta.name} was left out because its source is not in the file; its cells keep their values`,
          sheet: sheet.name,
        });
        continue;
      }

      const restored = structuredClone(meta);
      drop_saved_output_cells(sheet, restored);
      pivots.push(restored);
    }

    for (const pivot of pivots) {
      let id = pivot.id;
      for (let suffix = 2; used_ids.has(id); suffix++) id = `${pivot.id}-${suffix}`;
      pivot.id = id;
      used_ids.add(id);

      // Validation requires the anchor and a live range source inside their sheets.
      extendSheet(sheet, pivot.anchor.row, pivot.anchor.col);
      const source = pivot.source;
      if ("range" in source && !source.invalid) {
        const source_sheet = snapshot.sheets.find(
          (candidate) => candidate.id === source.range.sheet,
        );
        if (source_sheet) extendSheet(source_sheet, source.range.end.row, source.range.end.col);
      }
    }
    if (pivots.length > 0) sheet.pivots = pivots;
    if (output.length > 0) drop_output_cells(sheet, output);
  }

  if (formula_targets.length > 0) {
    const { captionNamesFormula: caption_names } = await import("./model/model-formula.js");
    for (const sheet of snapshot.sheets) {
      for (const cell of sheet.cells.flatMap((block) => block.cells)) {
        if (cell.value.kind !== "formula") continue;
        const src = caption_names(cell.value.src, sheet.name, formula_targets);
        if (src !== cell.value.src) cell.value = { ...cell.value, src };
      }
    }
  }

  // A cache stays opaque while any pivot table that shares it stays opaque.
  for (const [cache_part, users] of cache_users) {
    if (users.modelled === users.tables) modelled.add(cache_part);
  }
  return { modelled, tables };
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

interface WriteSource {
  readonly sheet: SheetSnapshot;
  /** Header row of a range source; table sources name fields by their columns. */
  readonly headerRow: number | undefined;
  readonly tableColumns: readonly string[] | undefined;
  readonly firstRow: number;
  readonly lastRow: number;
  readonly firstCol: number;
  readonly width: number;
  /** Attributes of `<worksheetSource>`. */
  readonly reference: string;
}

function resolve_write_source(
  snapshot: WorkbookSnapshot,
  pivot: PivotDefinition,
): WriteSource | string {
  const source = pivot.source;
  if (source.invalid) return "its source was deleted";
  if ("model" in source) return "a model pivot needs an Excel data-model binary";
  if ("table" in source) {
    for (const sheet of snapshot.sheets) {
      const table = sheet.tables?.find((candidate) => candidate.id === source.table);
      if (!table) continue;
      return {
        sheet,
        headerRow: undefined,
        tableColumns: table.columns.map((column) => column.name),
        firstRow: table.range.start.row + (table.headerRow ? 1 : 0),
        lastRow: table.range.end.row - (table.totalsRow ? 1 : 0),
        firstCol: table.range.start.col,
        width: table.columns.length,
        reference: `name="${escapeXml(encodeXstring(table.name))}"`,
      };
    }
    return "its source table is missing";
  }
  const { range } = source;
  const sheet = snapshot.sheets.find((candidate) => candidate.id === range.sheet);
  if (!sheet) return "its source sheet is missing";
  const rect = {
    r0: Math.min(range.start.row, range.end.row),
    c0: Math.min(range.start.col, range.end.col),
    r1: Math.max(range.start.row, range.end.row),
    c1: Math.max(range.start.col, range.end.col),
  };
  return {
    sheet,
    headerRow: rect.r0,
    tableColumns: undefined,
    firstRow: rect.r0 + 1,
    lastRow: rect.r1,
    firstCol: rect.c0,
    width: rect.c1 - rect.c0 + 1,
    reference: `ref="${rectA1(rect)}" sheet="${escapeXml(encodeXstring(sheet.name))}"`,
  };
}

/** Why the definition alone has no OOXML form, or undefined. */
function definition_blocker(pivot: PivotDefinition, width: number): string | undefined {
  const values = implicit_values(pivot);
  const groups = pivot.groups?.length ?? 0;
  const calculated = pivot.calculatedFields?.length ?? 0;
  const is_field = (field: number) =>
    Number.isInteger(field) &&
    field >= 0 &&
    (field < width || (field >= PIVOT_GROUP_FIELD_BASE && field - PIVOT_GROUP_FIELD_BASE < groups));
  const fields = [
    ...pivot.rows,
    ...pivot.columns,
    ...(pivot.filters ?? []).map((filter) => filter.field),
    ...(pivot.sort ?? []).map((sort) => sort.field),
    ...values.flatMap((value) => value.showValuesAs?.baseField ?? []),
  ];
  if (
    !fields.every(is_field) ||
    !values.every(
      (value) =>
        is_field(value.field) ||
        (value.field >= PIVOT_CALCULATED_FIELD_BASE &&
          value.field - PIVOT_CALCULATED_FIELD_BASE < calculated),
    ) ||
    (pivot.groups ?? []).some((group) => group.field >= width)
  ) {
    return "it names a field outside its source";
  }
  const axis_fields = [...pivot.rows, ...pivot.columns];
  if (new Set(axis_fields).size !== axis_fields.length) {
    return "it uses one field more than once on its axes";
  }
  if (values.some((value) => !SUBTOTAL_BY_AGGREGATION.has(value.aggregation))) {
    return "Excel pivot caches have no distinct count";
  }
  if (pivot.filters?.some((filter) => filter.values.length === 0)) {
    return "it filters out every value";
  }
  if (
    pivot.sort?.some(
      (sort) => sort.byValue && !("field" in (pivot.values[sort.byValue.value] ?? {})),
    )
  ) {
    return "it sorts by the values of a measure";
  }
  return undefined;
}

/** Value fields that aggregate a source field; measures have no pivot-cache form. */
function implicit_values(pivot: PivotDefinition) {
  return pivot.values.filter((value) => "field" in value);
}

/** Type and item statistics of one source field's data cells. */
class FieldStats {
  hasString = false;
  hasNumber = false;
  hasBoolean = false;
  hasBlank = false;
  hasFormula = false;
  hasLongText = false;
  isInteger = true;
  min = Number.POSITIVE_INFINITY;
  max = Number.NEGATIVE_INFINITY;
  /** Non-blank cells, formulas included; fewer than the data rows means blanks. */
  filled = 0;
  /** Distinct values in first-seen order, kept only for axis and filter fields. */
  readonly items: CellScalar[] | undefined;
  readonly #item_index: Map<CellScalar, number> | undefined;

  constructor(itemized: boolean) {
    this.items = itemized ? [] : undefined;
    this.#item_index = itemized ? new Map() : undefined;
  }

  noteCell(value: CellValue): void {
    if (value.kind !== "literal") {
      this.hasFormula = true;
      this.filled += 1;
      return;
    }
    if (value.value === null) return;
    this.filled += 1;
    this.noteValue(value.value);
  }

  noteValue(value: CellScalar): void {
    if (value === null) this.hasBlank = true;
    else if (typeof value === "string") {
      this.hasString = true;
      if (value.length > SHORT_TEXT_LIMIT) this.hasLongText = true;
    } else if (typeof value === "boolean") this.hasBoolean = true;
    else {
      this.hasNumber = true;
      if (!Number.isInteger(value)) this.isInteger = false;
      this.min = Math.min(this.min, value);
      this.max = Math.max(this.max, value);
    }
    if (this.#item_index && this.items && !this.#item_index.has(value)) {
      this.#item_index.set(value, this.items.length);
      this.items.push(value);
    }
  }

  /**
   * `CT_SharedItems` attributes; each default is written only when it is
   * false. With `dates`, the numbers are dates, as Excel writes the field a
   * date grouping groups.
   */
  attributes(dates = false): string {
    const kinds = Number(this.hasString) + Number(this.hasNumber) + Number(this.hasBoolean);
    const attributes: string[] = [];
    if (!this.hasString && !this.hasBlank && !this.hasBoolean && !this.hasFormula) {
      attributes.push('containsSemiMixedTypes="0"');
    }
    if (!this.hasString && !this.hasFormula) attributes.push('containsString="0"');
    if (this.hasBlank) attributes.push('containsBlank="1"');
    if (kinds > 1) attributes.push('containsMixedTypes="1"');
    if (this.hasNumber && dates) {
      if (kinds === 1 && !this.hasFormula) attributes.push('containsNonDate="0"');
      attributes.push(
        `containsDate="1" minDate="${serialIsoDate(this.min)}" maxDate="${serialIsoDate(this.max)}"`,
      );
    } else if (this.hasNumber) {
      attributes.push('containsNumber="1"');
      if (this.isInteger) attributes.push('containsInteger="1"');
      attributes.push(`minValue="${this.min}" maxValue="${this.max}"`);
    }
    if (this.hasLongText) attributes.push('longText="1"');
    return attributes.length > 0 ? ` ${attributes.join(" ")}` : "";
  }
}

interface WritePlan {
  readonly owner: SheetSnapshot;
  readonly pivot: PivotDefinition;
  readonly source: WriteSource;
  readonly headers: (CellValue | undefined)[];
  readonly fields: FieldStats[];
  /** The own number format of each field's first data cell, which Excel's cache field records. */
  readonly formats: (string | undefined)[];
}

/** A pivot cache part already written, which a later pivot may share. */
interface WrittenCache {
  /** The number in the part name `pivotCacheDefinition<number>.xml`. */
  readonly number: number;
  /** The workbook's `cacheId`, which the pivot tables name. */
  readonly cacheId: number;
  /** The x14 `pivotCacheId`, which slicer caches name. */
  readonly pivotCacheId: number;
  /** The part's bytes. */
  readonly data: Uint8Array;
}

/**
 * The source fields whose items a pivot's cache lists: its axis and filter
 * fields, and the base fields of its groupings and of Show Values As, which
 * list their items too: with no records, Excel places a grouping's items
 * from its base field's items.
 */
function own_itemized_fields(pivot: PivotDefinition): number[] {
  return [
    ...pivot.rows,
    ...pivot.columns,
    ...(pivot.filters ?? []).map((filter) => filter.field),
    ...(pivot.groups ?? []).map((group) => group.field),
    ...pivot.values.flatMap((value) =>
      "field" in value ? (value.showValuesAs?.baseField ?? []) : [],
    ),
  ];
}

function new_plan(
  owner: SheetSnapshot,
  pivot: PivotDefinition,
  source: WriteSource,
  with_fields: boolean,
  more_items: Iterable<number> = [],
): WritePlan {
  const itemized = new Set([...own_itemized_fields(pivot), ...more_items]);
  return {
    owner,
    pivot,
    source,
    headers: [],
    formats: [],
    fields: with_fields
      ? Array.from({ length: source.width }, (_, field) => new FieldStats(itemized.has(field)))
      : [],
  };
}

/**
 * Read every plan's header and data cells in one pass over each source sheet.
 * Blocks outside every source are skipped, so the cost is the source cells
 * plus one bounds check per other block.
 */
function scan_sources(plans: readonly WritePlan[], context: XlsxCodecContext): void {
  const by_sheet = new Map<SheetSnapshot, WritePlan[]>();
  for (const plan of plans) {
    const sheet_plans = by_sheet.get(plan.source.sheet) ?? [];
    sheet_plans.push(plan);
    by_sheet.set(plan.source.sheet, sheet_plans);
  }
  for (const [sheet, sheet_plans] of by_sheet) {
    for (const block of sheet.cells) {
      checkAbort(context);
      const touching = sheet_plans.filter(
        ({ source }) =>
          block.startRow <= source.lastRow &&
          block.startRow + block.rowCount > (source.headerRow ?? source.firstRow) &&
          block.startCol < source.firstCol + source.width &&
          block.startCol + block.colCount > source.firstCol,
      );
      if (touching.length === 0) continue;
      for (const cell of block.cells) {
        const row = block.startRow + cell.rowOffset;
        const col = block.startCol + cell.colOffset;
        for (const { source, headers, fields, formats } of touching) {
          const field = col - source.firstCol;
          if (field < 0 || field >= source.width) continue;
          if (row === source.headerRow) headers[field] = cell.value;
          else if (row >= source.firstRow && row <= source.lastRow) {
            fields[field]?.noteCell(cell.value);
            if (row === source.firstRow) formats[field] = cell.style?.numberFormat;
          }
        }
      }
    }
  }
}

/** Cache field names, or why the source header row cannot name the fields. */
function field_names(plan: WritePlan): string[] | string {
  const { source, headers } = plan;
  let names: string[];
  if (source.tableColumns) names = [...source.tableColumns];
  else {
    names = [];
    for (let field = 0; field < source.width; field++) {
      const header = headers[field];
      if (header === undefined || (header.kind === "literal" && header.value === null)) {
        return "its source header row has a blank cell";
      }
      if (header.kind !== "literal") return "its source header row has a formula";
      const value = header.value;
      names.push(typeof value === "boolean" ? (value ? "TRUE" : "FALSE") : String(value));
    }
  }
  if (names.some((name) => name.length === 0)) return "its source header row has a blank cell";

  const seen = new Set<string>();
  return names.map((header) => {
    const name = unique_field_name(header, seen);
    seen.add(workbookTableNameKey(name));
    return name;
  });
}

/**
 * `name`, numbered as Excel keeps cache field names unique ("Region",
 * "Region2"), against the name keys `taken`.
 */
function unique_field_name(name: string, taken: ReadonlySet<string>): string {
  let unique = name;
  for (let suffix = 2; taken.has(workbookTableNameKey(unique)); suffix++) {
    unique = `${name}${suffix}`;
  }
  return unique;
}

/** A grouped field as the cache writes it. */
interface WriteGroup {
  readonly group: PivotFieldGroup;
  /** Its cache field: its source field for Excel's own grouping of it, else one after the source's. */
  readonly index: number;
  readonly items: readonly GroupItem[];
  /** Its `rangePr` or `discretePr`. */
  readonly xml: string;
}

/** Where the fields of a definition sit among the cache fields the writer writes. */
interface CacheLayout {
  /** Every cache field's name: the source's, the grouped fields' and the calculated fields'. */
  readonly names: readonly string[];
  /** Grouped cache fields by cache field. */
  readonly groups: ReadonlyMap<number, WriteGroup>;
  /** The cache field of the first calculated field. */
  readonly calculated: number;
  /** The `par` of each cache field in a chain of groupings of one source field. */
  readonly parents: ReadonlyMap<number, number>;
  /** The cache field of a definition's field. */
  cache_of(field: number): number;
  /** The position of `item` among the items of a definition's field, or -1. */
  position(field: number, item: CellScalar): number;
  /** The keys of a cache field's items, in the order its pivot field lists them. */
  items_of(index: number): readonly CellScalar[] | undefined;
}

/**
 * The cache fields of a plan whose source is scanned, or why the definition
 * names an item its source does not hold. Lists the values a definition
 * names beyond the source's as items too, and sorts every field's items in
 * Excel's order, so a shared item's index is its position in the pivot field
 * (the index `baseItem` and `pivotArea` references use).
 */
function cache_layout(plan: WritePlan, source_names: readonly string[]): CacheLayout | string {
  const { pivot, fields: stats } = plan;
  for (const filter of pivot.filters ?? []) {
    for (const value of filter.values) stats[filter.field]?.noteValue(value);
  }
  for (const group of pivot.groups ?? []) {
    if (!("items" in group)) continue;
    for (const entry of group.items)
      for (const item of entry.items) stats[group.field]?.noteValue(item);
  }
  const data_rows = Math.max(0, plan.source.lastRow - plan.source.firstRow + 1);
  for (const field of stats) {
    if (!field.items) continue;
    if (field.filled < data_rows) field.noteValue(null);
    for (const [index, item] of sortScalars(field.items).entries()) field.items[index] = item;
  }

  // A field the definition reads ungrouped keeps its items; its groupings get cache fields of their own.
  const values = implicit_values(pivot);
  const ungrouped = new Set([
    ...pivot.rows,
    ...pivot.columns,
    ...(pivot.filters ?? []).map((filter) => filter.field),
    ...(pivot.labelFilters ?? []).map((filter) => filter.field),
    ...(pivot.valueFilters ?? []).map((filter) => filter.field),
    ...(pivot.sort ?? []).map((sort) => sort.field),
    ...values.flatMap((value) => value.showValuesAs?.baseField ?? []),
  ]);
  const names = [...source_names];
  const seen = new Set(names.map(workbookTableNameKey));
  const add_name = (name: string) => {
    const unique = unique_field_name(name, seen);
    seen.add(workbookTableNameKey(unique));
    names.push(unique);
  };
  const written: WriteGroup[] = [];
  // The reader lists groupings in cache field order, so only groupings that
  // lead the list, in source field order, can be a source field's own.
  let last_own = -1;
  for (const group of pivot.groups ?? []) {
    const base = stats[group.field];
    const header = source_names[group.field] ?? "";
    let items: GroupItem[] | undefined;
    let xml: string;
    if ("items" in group) {
      const listed = itemGroupItems(group.items, base?.items ?? []);
      items = listed.items;
      xml = `<discretePr count="${listed.members.length}">${listed.members.map((member) => `<x v="${member}"/>`).join("")}</discretePr>`;
    } else {
      const rule: RangeRule =
        "dates" in group ? { dates: group.dates } : { numbers: group.numbers };
      const { start, end } = rangeBounds(rule, base?.min ?? 0, base?.max ?? 0);
      items = rangeGroupItems(rule, start, end, base?.isInteger ?? true);
      if (!items) return "it groups a field into more items than an Excel field holds";
      xml = rangePrXml(rule, start, end);
    }
    const caption = group.name ?? default_group_caption(group, header);
    // Excel's Group Field groups the source field itself and keeps its caption.
    const is_own =
      !("items" in group) &&
      caption === header &&
      !ungrouped.has(group.field) &&
      group.field > last_own &&
      written.every((entry) => entry.index < plan.source.width);
    if (is_own) last_own = group.field;
    written.push({ group, index: is_own ? group.field : names.length, items, xml });
    if (!is_own) add_name(caption);
  }
  const calculated = names.length;
  for (const field of pivot.calculatedFields ?? []) add_name(field.name);

  // Each source field's groupings chain from it, as Excel links a field to the one it groups into.
  // Date levels chain from finer to coarser whatever their order in the definition: Excel
  // 16.0.20625 repairs a file whose Months field has Days as its parent.
  const fineness = (group: PivotFieldGroup) =>
    "dates" in group ? DATE_PART_FINENESS.indexOf(group.dates.by) : -1;
  const chained = [...written].sort((left, right) => fineness(left.group) - fineness(right.group));
  const parents = new Map<number, number>();
  const chain_ends = new Map<number, number>();
  for (const { group, index } of chained) {
    if (index === group.field) continue;
    parents.set(chain_ends.get(group.field) ?? group.field, index);
    chain_ends.set(group.field, index);
  }
  const groups = new Map(written.map((entry) => [entry.index, entry]));
  const group_keys = new Map(
    written.map((entry) => [entry.index, entry.items.map((item) => item.key)]),
  );
  const cache_of = (field: number): number => {
    if (field < PIVOT_GROUP_FIELD_BASE) return field;
    if (field < PIVOT_CALCULATED_FIELD_BASE) {
      return written[field - PIVOT_GROUP_FIELD_BASE]?.index ?? field;
    }
    return calculated + field - PIVOT_CALCULATED_FIELD_BASE;
  };
  const items_of = (index: number): readonly CellScalar[] | undefined =>
    group_keys.get(index) ?? stats[index]?.items;
  const layout: CacheLayout = {
    names,
    groups,
    calculated,
    parents,
    cache_of,
    items_of,
    position: (field, item) =>
      (items_of(cache_of(field)) ?? []).findIndex((key) => samePivotItem(key, item)),
  };

  for (const value of values) {
    const show = value.showValuesAs;
    if (
      show?.baseField !== undefined &&
      typeof show.baseItem === "object" &&
      layout.position(show.baseField, show.baseItem.item) < 0
    ) {
      return "its Show Values As names a base item its source does not hold";
    }
  }
  for (const sort of pivot.sort ?? []) {
    const other = sort.axis === "rows" ? pivot.columns : pivot.rows;
    const column = sort.byValue?.column ?? [];
    if (
      column.length > other.length ||
      column.some((item, at) => layout.position(other[at] ?? -1, item) < 0)
    ) {
      return "it sorts by the values of an item its source does not hold";
    }
  }
  return layout;
}

/** Why `pivot` cannot be written as native OOXML, or undefined when it can. */
function native_write_blocker(
  snapshot: WorkbookSnapshot,
  pivot: PivotDefinition,
  context: XlsxCodecContext,
): string | undefined {
  const source = resolve_write_source(snapshot, pivot);
  if (typeof source === "string") return source;
  const blocker = definition_blocker(pivot, source.width);
  if (blocker !== undefined) return blocker;
  const plan = new_plan(source.sheet, pivot, source, true);
  scan_sources([plan], context);
  const names = field_names(plan);
  if (typeof names === "string") return names;
  const layout = cache_layout(plan, names);
  return typeof layout === "string" ? layout : undefined;
}

/** A shared item; with `dates`, a number is a date (`d`). */
function shared_item_xml(value: CellScalar, dates = false): string {
  if (value === null) return "<m/>";
  if (typeof value === "string") return `<s v="${escapeXml(encodeXstring(value))}"/>`;
  if (typeof value === "boolean") return `<b v="${value ? 1 : 0}"/>`;
  return dates ? `<d v="${serialIsoDate(value)}"/>` : `<n v="${value}"/>`;
}

/**
 * The number format of source field `field`: its first data cell's, else its
 * column's. Excel records it on the cache field and shows the field's pivot
 * labels in it, so a date field lists dates.
 */
function field_number_format(plan: WritePlan, field: number): string | undefined {
  const column = plan.source.sheet.columns[plan.source.firstCol + field];
  return plan.formats[field] ?? column?.cellStyle?.numberFormat ?? column?.numberFormat;
}

function cache_definition_xml(
  plan: WritePlan,
  layout: CacheLayout,
  pivot_cache_id: number,
  styles: StylesRegistry,
  context: XlsxCodecContext,
): Uint8Array {
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  // saveData="0" declares that no records part exists; refreshOnLoad makes
  // the reading application rebuild the cache and the output from the source.
  xml.append(
    `<pivotCacheDefinition xmlns="${MAIN_NS}" saveData="0" refreshOnLoad="1" createdVersion="${PIVOT_APP_VERSION}" refreshedVersion="${PIVOT_APP_VERSION}" minRefreshableVersion="${PIVOT_MIN_VERSION}">`,
  );
  xml.append(
    `<cacheSource type="worksheet"><worksheetSource ${plan.source.reference}/></cacheSource>`,
  );
  xml.append(`<cacheFields count="${layout.names.length}">`);
  // Excel repairs a date grouping of a field whose items are numbers, not dates.
  const date_bases = new Set(
    (plan.pivot.groups ?? []).flatMap((group) => ("dates" in group ? [group.field] : [])),
  );
  const field_group = (index: number) => {
    const parent = layout.parents.get(index);
    const par = parent === undefined ? "" : ` par="${parent}"`;
    const written = layout.groups.get(index);
    if (!written) {
      if (par) xml.append(`<fieldGroup${par}/>`);
      return;
    }
    xml.append(`<fieldGroup${par} base="${written.group.field}">${written.xml}`);
    xml.append(`<groupItems count="${written.items.length}">`);
    for (const item of written.items) xml.append(shared_item_xml(item.label));
    xml.append("</groupItems></fieldGroup>");
  };
  for (const [index, name] of layout.names.entries()) {
    const caption = escapeXml(encodeXstring(name));
    if (index >= layout.calculated) {
      // Excel keeps the formula without the = its dialog shows.
      const formula = plan.pivot.calculatedFields?.[index - layout.calculated]?.formula ?? "";
      xml.append(
        `<cacheField name="${caption}" numFmtId="0" formula="${escapeXml(encodeXstring(formula.replace(/^\s*=/, "")))}" databaseField="0"/>`,
      );
      continue;
    }
    const stats = plan.fields[index];
    if (!stats) {
      xml.append(`<cacheField name="${caption}" numFmtId="0" databaseField="0">`);
      field_group(index);
      xml.append("</cacheField>");
      continue;
    }
    const format = field_number_format(plan, index);
    const format_id = format === undefined ? 0 : styles.numberFormatId(format);
    xml.append(`<cacheField name="${caption}" numFmtId="${format_id}">`);
    const dates = date_bases.has(index);
    if (stats.items) {
      xml.append(`<sharedItems${stats.attributes(dates)} count="${stats.items.length}">`);
      for (const value of stats.items) xml.append(shared_item_xml(value, dates));
      xml.append("</sharedItems>");
    } else xml.append(`<sharedItems${stats.attributes(dates)}/>`);
    field_group(index);
    xml.append("</cacheField>");
  }
  // Slicers name a cache by its x14 pivotCacheId ([MS-XLSX] CT_PivotCacheDefinition).
  xml.append(
    `</cacheFields><extLst><ext uri="${PIVOT_CACHE_EXT}" xmlns:x14="${X14_NS}"><x14:pivotCacheDefinition pivotCacheId="${pivot_cache_id}"/></ext></extLst></pivotCacheDefinition>`,
  );
  return xml.finish();
}

/**
 * What a native pivot's `<location>` covers: the saved output it was read
 * with, written as its cells, or the engine's current output, which the
 * export writes as the cells of an installed spill.
 */
interface PivotPlacement {
  readonly saved: CellRect | undefined;
  readonly output: DashboardItemExport | undefined;
}

/** The engine's current output of the pivot that `plan` writes, if core sent one. */
function output_of(
  outputs: readonly DashboardExport[],
  plan: WritePlan,
): DashboardItemExport | undefined {
  return outputs
    .find((entry) => entry.sheet === plan.owner.id)
    ?.items.find((item) => item.id === plan.pivot.id);
}

/**
 * The attributes of a pivot's `<location>`: its report body, below the
 * report filter rows and the blank row under them (`above` rows), and the
 * offsets of its first header row, data row and data column, as Excel saves
 * them. Without output to cover, a one-cell location at the anchor, which
 * the reading application lays out on refresh. Excel puts the header row at
 * offset 0 only when the column axis holds just the Values field, as with two
 * value fields and no column field.
 */
function location_attributes(
  pivot: PivotDefinition,
  placement: PivotPlacement,
  above: number,
): string {
  const top = pivot.anchor.row + above;
  const { saved, output } = placement;
  const body_rows = output ? output.cells.length - above : 0;
  const body_cols = output?.reportCols ?? 0;
  if (
    output?.headerRows !== undefined &&
    output.labelCols !== undefined &&
    output.headerRows >= above &&
    body_rows > output.headerRows - above &&
    body_cols > 0
  ) {
    const values_on_columns = pivot.values.length > 1 && pivot.valuesOnRows !== true;
    const header_row = pivot.columns.length === 0 && values_on_columns ? 0 : 1;
    const ref = rectA1({
      r0: top,
      c0: pivot.anchor.col,
      r1: top + body_rows - 1,
      c1: pivot.anchor.col + body_cols - 1,
    });
    return `ref="${ref}" firstHeaderRow="${header_row}" firstDataRow="${output.headerRows - above}" firstDataCol="${output.labelCols}"`;
  }
  // Saved output is written as the rendered cells, so the location covers them.
  const ref =
    saved && saved.r1 >= saved.r0 + above
      ? rectA1({ ...saved, r0: saved.r0 + above })
      : cellA1(top, pivot.anchor.col);
  return `ref="${ref}" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"`;
}

/**
 * The rectangle that `pivot.savedOutput` fills, when the writer can store
 * those values as the pivot's rendered cells: inside the sheet, with no other
 * cell in it. A cell there is a user value that blocks the output, and it
 * must survive the save.
 */
function saved_output_rect(sheet: SheetSnapshot, pivot: PivotDefinition): CellRect | undefined {
  const saved = pivot.savedOutput;
  if (!saved) return undefined;
  const rect = {
    r0: pivot.anchor.row,
    c0: pivot.anchor.col,
    r1: pivot.anchor.row + saved.rows - 1,
    c1: pivot.anchor.col + saved.cols - 1,
  };
  if (rect.r1 >= sheet.rowCount || rect.c1 >= sheet.columns.length) return undefined;

  for (const block of sheet.cells) {
    if (
      block.startRow > rect.r1 ||
      block.startRow + block.rowCount <= rect.r0 ||
      block.startCol > rect.c1 ||
      block.startCol + block.colCount <= rect.c0
    ) {
      continue;
    }
    for (const cell of block.cells) {
      const row = block.startRow + cell.rowOffset;
      const col = block.startCol + cell.colOffset;
      if (row >= rect.r0 && row <= rect.r1 && col >= rect.c0 && col <= rect.c1) return undefined;
    }
  }
  return rect;
}

/**
 * The current output of a pivot kept in metadata as one cell block at its
 * anchor, each value with its number format; blank cells write nothing.
 */
function output_block(pivot: PivotDefinition, output: DashboardItemExport): CellBlock {
  const cells: SnapshotCell[] = [];
  let cols = 0;
  for (const [row, values] of output.cells.entries()) {
    cols = Math.max(cols, values.length);
    for (const [col, value] of values.entries()) {
      const format = output.numberFormats[row]?.[col] ?? null;
      if (value === null && format === null) continue;
      cells.push(staticCell(row, col, value, format, false));
    }
  }
  return {
    startRow: pivot.anchor.row,
    startCol: pivot.anchor.col,
    rowCount: output.cells.length,
    colCount: cols,
    cells,
  };
}

/**
 * Remove the cells of `sheet` that hold `pivot`'s saved output: the values
 * the writer wrote for a pivot it kept in metadata. A cell another
 * application changed stays, as user data that blocks the pivot.
 */
function drop_saved_output_cells(sheet: SheetSnapshot, pivot: PivotDefinition): void {
  const saved = pivot.savedOutput;
  if (!saved) return;
  for (const block of sheet.cells) {
    block.cells = block.cells.filter((cell) => {
      const row = block.startRow + cell.rowOffset - pivot.anchor.row;
      const col = block.startCol + cell.colOffset - pivot.anchor.col;
      if (row < 0 || row >= saved.rows || col < 0 || col >= saved.cols) return true;
      return (
        cell.value.kind !== "literal" || cell.value.value !== saved.cells[row * saved.cols + col]
      );
    });
  }
}

/** The saved output as one cell block; blank values write no cell. */
function saved_output_block(
  saved: NonNullable<PivotDefinition["savedOutput"]>,
  rect: CellRect,
): CellBlock {
  const cells: SnapshotCell[] = [];
  saved.cells.forEach((value, offset) => {
    if (value === null) return;
    cells.push({
      rowOffset: Math.floor(offset / saved.cols),
      colOffset: offset % saved.cols,
      value: { kind: "literal", value },
    });
  });
  return {
    startRow: rect.r0,
    startCol: rect.c0,
    rowCount: saved.rows,
    colCount: saved.cols,
    cells,
  };
}

/**
 * `sheet` with the output `blocks` of its pivots added as cells. Excel
 * repairs a worksheet that holds two records for one cell by removing cells
 * ("Removed Records: Cell information"), so an output cell over a cell that
 * holds only a style takes its place and keeps that style under the output's
 * number format, as the grid shows the pivot. A cell that holds a value is
 * user data: it stays, and the output cell there is not written.
 */
function with_output_cells(sheet: SheetSnapshot, blocks: readonly CellBlock[]): SheetSnapshot {
  // Cells outside the sheet are not written, so in-sheet positions key them.
  const width = sheet.columns.length;
  const position = (block: CellBlock, cell: SnapshotCell): number | undefined => {
    const row = block.startRow + cell.rowOffset;
    const col = block.startCol + cell.colOffset;
    return row < sheet.rowCount && col < width ? row * width + col : undefined;
  };

  const outputs = new Map<number, SnapshotCell>();
  for (const block of blocks) {
    for (const cell of block.cells) {
      const at = position(block, cell);
      if (at !== undefined) outputs.set(at, cell);
    }
  }
  const area: CellRect = {
    r0: Math.min(...blocks.map((block) => block.startRow)),
    c0: Math.min(...blocks.map((block) => block.startCol)),
    r1: Math.max(...blocks.map((block) => block.startRow + block.rowCount - 1)),
    c1: Math.max(...blocks.map((block) => block.startCol + block.colCount - 1)),
  };

  // Each output cell a sheet cell covers: the cell it is written as, or null where a value stays.
  const covered = new Map<SnapshotCell, SnapshotCell | null>();
  const cells = sheet.cells.map((block) => {
    if (
      block.startRow > area.r1 ||
      block.startRow + block.rowCount <= area.r0 ||
      block.startCol > area.c1 ||
      block.startCol + block.colCount <= area.c0
    ) {
      return block;
    }
    const kept = block.cells.filter((cell) => {
      const at = position(block, cell);
      const output = at === undefined ? undefined : outputs.get(at);
      if (output === undefined) return true;
      if (cell.value.kind !== "literal" || cell.value.value !== null) {
        covered.set(output, null);
        return true;
      }
      const style = cell.style && { ...cell.style, ...output.style };
      covered.set(output, style ? { ...output, style } : output);
      return false;
    });
    return kept.length === block.cells.length ? block : { ...block, cells: kept };
  });
  if (covered.size === 0) return { ...sheet, cells: [...sheet.cells, ...blocks] };

  const written = blocks.map((block) => ({
    ...block,
    cells: block.cells.flatMap((cell) => {
      const replacement = covered.get(cell);
      return replacement === null ? [] : [replacement ?? cell];
    }),
  }));
  return { ...sheet, cells: [...cells, ...written] };
}

/**
 * The `dataField` of a value field: its summary, number format and Show
 * Values As, Excel 2010's in an `x14:dataField`. Excel writes base field and
 * base item 0 when a calculation reads neither.
 */
function data_field_xml(
  value: Extract<PivotValueField, { field: number }>,
  name: string,
  layout: CacheLayout,
  styles: StylesRegistry,
): string {
  const subtotal = SUBTOTAL_BY_AGGREGATION.get(value.aggregation) ?? "sum";
  // A share without its own format shows as 0.00%, the built-in format 10, as Excel writes it.
  const format = pivotValueNumberFormat(value);
  const show = value.showValuesAs;
  const spec = show ? SHOW_AS[show.calculation] : undefined;
  const base_field = show?.baseField;
  const base_item = show?.baseItem;
  let item_index = 0;
  if (base_item === "previous") item_index = PREVIOUS_ITEM;
  else if (base_item === "next") item_index = NEXT_ITEM;
  else if (base_item && base_field !== undefined) {
    item_index = Math.max(0, layout.position(base_field, base_item.item));
  }
  const head = [
    "<dataField",
    ` name="${escapeXml(encodeXstring(name))}"`,
    ` fld="${layout.cache_of(value.field)}"`,
    subtotal === "sum" ? "" : ` subtotal="${subtotal}"`,
    spec && !spec.x14 ? ` showDataAs="${spec.type}"` : "",
    ` baseField="${base_field === undefined ? 0 : layout.cache_of(base_field)}" baseItem="${item_index}"`,
    format ? ` numFmtId="${styles.numberFormatId(format)}"` : "",
  ].join("");
  return spec?.x14
    ? `${head}><extLst><ext uri="${DATA_FIELD_EXT}" xmlns:x14="${X14_NS}"><x14:dataField pivotShowAs="${spec.type}"/></ext></extLst></dataField>`
    : `${head}/>`;
}

function pivot_table_xml(
  plan: WritePlan,
  layout: CacheLayout,
  cache_id: number,
  placement: PivotPlacement,
  charts: readonly PivotTableChart[],
  styles: StylesRegistry,
  context: XlsxCodecContext,
): Uint8Array {
  const { pivot } = plan;
  const { cache_of } = layout;
  // Each field's Field Settings over the pivot-wide Design settings, by cache field.
  const settings_of = new Map(
    (pivot.fields ?? []).map((settings) => [cache_of(settings.field), settings] as const),
  );
  // A field's sort replaces its manual order, as the engine reads them.
  const sorted_fields = new Set((pivot.sort ?? []).map((entry) => cache_of(entry.field)));
  const manual_of = (field: number): readonly CellScalar[] | undefined => {
    const order = settings_of.get(field)?.itemOrder;
    return order && order.length > 0 && !sorted_fields.has(field) ? order : undefined;
  };
  const compact = (pivot.layout ?? "compact") === "compact";
  const form_of = (field: number): PivotLayout =>
    settings_of.get(field)?.layout ?? pivot.layout ?? "compact";
  const subtotal_of = (field: number): boolean => {
    const setting = settings_of.get(field)?.subtotals;
    return setting !== undefined ? setting === "automatic" : pivot.subtotals !== false;
  };
  const top_of = (field: number): boolean =>
    settings_of.get(field)?.subtotalsAtTop ?? pivot.subtotals !== "bottom";
  const rows = new Set(pivot.rows.map(cache_of));
  const columns = new Set(pivot.columns.map(cache_of));
  const data_fields = implicit_values(pivot);
  const values = new Set(data_fields.map((value) => cache_of(value.field)));
  const filters = new Map(
    (pivot.filters ?? []).map((filter) => [cache_of(filter.field), filter] as const),
  );
  const pages = [...filters.keys()].filter((field) => !rows.has(field) && !columns.has(field));
  const page_set = new Set(pages);
  const sorts = new Map(
    (pivot.sort ?? [])
      .filter((sort) => (sort.axis === "rows" ? rows : columns).has(cache_of(sort.field)))
      .map((sort) => [cache_of(sort.field), sort] as const),
  );
  // A value field's data field skips the measures before it.
  const data_index = (value_field: number): number | undefined => {
    const value = pivot.values[value_field];
    return value && "field" in value
      ? pivot.values.slice(0, value_field).filter((candidate) => "field" in candidate).length
      : undefined;
  };
  const areas: PivotAreaFields = {
    dataIndex: data_index,
    cacheOf: cache_of,
    position: (field, item) => layout.position(field, item),
  };

  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  const options = [
    compact ? "" : ' compact="0" compactData="0"',
    pivot.rowTotals === false ? ' rowGrandTotals="0"' : "",
    pivot.columnTotals === false ? ' colGrandTotals="0"' : "",
    pivot.valuesOnRows === true && pivot.values.length > 1 ? ' dataOnRows="1"' : "",
    pivot.showFieldHeaders === false ? ' showHeaders="0"' : "",
    pivot.compactIndent !== undefined && pivot.compactIndent !== 1
      ? ` indent="${pivot.compactIndent}"`
      : "",
    pivot.emptyCellText !== undefined
      ? ` showMissing="1" missingCaption="${escapeXml(encodeXstring(pivot.emptyCellText))}"`
      : "",
    pivot.errorText !== undefined
      ? ` showError="1" errorCaption="${escapeXml(encodeXstring(pivot.errorText))}"`
      : "",
    pivot.rowHeaderCaption !== undefined
      ? ` rowHeaderCaption="${escapeXml(encodeXstring(pivot.rowHeaderCaption))}"`
      : "",
    pivot.columnHeaderCaption !== undefined
      ? ` colHeaderCaption="${escapeXml(encodeXstring(pivot.columnHeaderCaption))}"`
      : "",
  ].join("");
  xml.append(
    `<pivotTableDefinition xmlns="${MAIN_NS}" name="${escapeXml(encodeXstring(pivot.name))}" cacheId="${cache_id}" dataCaption="Values" createdVersion="${PIVOT_APP_VERSION}" updatedVersion="${PIVOT_APP_VERSION}" minRefreshableVersion="${PIVOT_MIN_VERSION}"${pivot.autofitColumns === false ? "" : ' useAutoFormatting="1"'}${pivot.preserveFormatting === false ? ' preserveFormatting="0"' : ""} itemPrintTitles="1" outline="1" outlineData="1"${options}${pivot.enableShowDetails === false ? ' enableDrill="0"' : ""}${pivot.showExpandButtons === false ? ' showDrill="0"' : ""}>`,
  );
  const above = pages.length > 0 ? pages.length + PAGE_FILTER_GAP_ROWS : 0;
  xml.append(
    `<location ${location_attributes(pivot, placement, above)}${pages.length > 0 ? ` rowPageCount="${pages.length}" colPageCount="1"` : ""}/>`,
  );

  xml.append(`<pivotFields count="${layout.names.length}">`);
  for (let field = 0; field < layout.names.length; field++) {
    if (field >= layout.calculated) {
      // A calculated field only summarizes, as Excel's PivotTable Fields list allows.
      xml.append(
        `<pivotField${values.has(field) ? ' dataField="1"' : ""} dragToRow="0" dragToCol="0" dragToPage="0" showAll="0" defaultSubtotal="0"/>`,
      );
      continue;
    }
    const on_axis = rows.has(field) || columns.has(field);
    const axis = rows.has(field)
      ? ' axis="axisRow"'
      : columns.has(field)
        ? ' axis="axisCol"'
        : page_set.has(field)
          ? ' axis="axisPage"'
          : "";
    const filter = filters.get(field);
    const form = form_of(field);
    const settings = settings_of.get(field);
    const sort = sorts.get(field);
    const grouping = layout.groups.get(field)?.group;
    const range_group = grouping !== undefined && !("items" in grouping);
    const attributes = [
      settings?.name !== undefined ? ` name="${escapeXml(encodeXstring(settings.name))}"` : "",
      axis,
      values.has(field) ? ' dataField="1"' : "",
      form === "tabular" ? ' compact="0" outline="0"' : form === "outline" ? ' compact="0"' : "",
      page_set.has(field) && filter ? ' multipleItemSelectionAllowed="1"' : "",
      ' showAll="0"',
      // A manual item order is Excel's default sort type, manual, so it writes
      // none. Nor does Excel for a date or number grouping it lists in item
      // order; given `ascending`, it sorts those items again as it loads the
      // file, which moves the item a sort by value names (verified in Excel
      // 16.0.20625).
      on_axis && !manual_of(field) && (sort !== undefined || !range_group)
        ? ` sortType="${sort?.descending ? "descending" : "ascending"}"`
        : "",
      on_axis && !subtotal_of(field) ? ' defaultSubtotal="0"' : "",
      on_axis && !top_of(field) ? ' subtotalTop="0"' : "",
      (settings?.blankRowAfter ?? (pivot.blankRows === true && rows.has(field)))
        ? ' insertBlankRow="1"'
        : "",
      settings?.pageBreakAfter ? ' insertPageBreak="1"' : "",
    ].join("");
    // A field's Repeat item labels, where it differs from the pivot's, is Excel 2010's.
    const field_extension =
      settings?.repeatLabels === undefined
        ? ""
        : `<extLst><ext uri="${PIVOT_FIELD_EXT}" xmlns:x14="${X14_NS}"><x14:pivotField fillDownLabels="${settings.repeatLabels ? 1 : 0}"/></ext></extLst>`;
    const items = axis ? layout.items_of(field) : undefined;
    if (!items) {
      xml.append(
        field_extension
          ? `<pivotField${attributes}>${field_extension}</pivotField>`
          : `<pivotField${attributes}/>`,
      );
      continue;
    }
    const keep = filter ? new Set(filter.values) : undefined;
    const with_default = subtotal_of(field) || page_set.has(field);
    const collapsed = pivot.collapsed?.find((entry) => cache_of(entry.field) === field);
    xml.append(`<pivotField${attributes}><items count="${items.length + Number(with_default)}">`);
    for (const index of item_order(items, manual_of(field))) {
      const item = items[index] ?? null;
      const hidden = keep !== undefined && !keep.has(item);
      const name = pivot.itemNames?.find(
        (entry) => cache_of(entry.field) === field && samePivotItem(entry.item, item),
      )?.name;
      const folded = collapsed !== undefined && isCollapsedItem(collapsed, item);
      xml.append(
        `<item${name !== undefined ? ` n="${escapeXml(encodeXstring(name))}"` : ""} x="${index}"${hidden ? ' h="1"' : ""}${folded ? ' sd="0"' : ""}/>`,
      );
    }
    if (with_default) xml.append('<item t="default"/>');
    xml.append(`</items>${sortScopeXml(pivot, sort, areas)}${field_extension}</pivotField>`);
  }
  xml.append("</pivotFields>");

  // Σ Values is a row or column field with two or more values, at its position.
  const with_values = (fields: readonly number[], on_axis: boolean): number[] => {
    if (!on_axis || pivot.values.length < 2) return [...fields];
    const at = Math.min(pivot.valuesPosition ?? fields.length, fields.length);
    return [...fields.slice(0, at), VALUES_FIELD, ...fields.slice(at)];
  };
  const row_fields = with_values(pivot.rows.map(cache_of), pivot.valuesOnRows === true);
  if (row_fields.length > 0) {
    xml.append(`<rowFields count="${row_fields.length}">`);
    for (const field of row_fields) xml.append(`<field x="${field}"/>`);
    xml.append("</rowFields>");
  }
  const row_axis = { fields: pivot.rows, valuesAt: row_fields.indexOf(VALUES_FIELD) };
  xml.append(axisItemsXml("rowItems", row_axis, placement.output?.rowLines ?? [], areas));
  const column_fields = with_values(pivot.columns.map(cache_of), pivot.valuesOnRows !== true);
  if (column_fields.length > 0) {
    xml.append(`<colFields count="${column_fields.length}">`);
    for (const field of column_fields) xml.append(`<field x="${field}"/>`);
    xml.append("</colFields>");
  }
  const column_axis = { fields: pivot.columns, valuesAt: column_fields.indexOf(VALUES_FIELD) };
  xml.append(axisItemsXml("colItems", column_axis, placement.output?.columnLines ?? [], areas));
  if (pages.length > 0) {
    xml.append(`<pageFields count="${pages.length}">`);
    for (const field of pages) xml.append(`<pageField fld="${field}" hier="-1"/>`);
    xml.append("</pageFields>");
  }
  if (data_fields.length > 0) {
    xml.append(`<dataFields count="${data_fields.length}">`);
    // Excel names every value field: its own name, else its caption, with its
    // position after it when an earlier field has that name ("Sum of
    // Units2"). Without a name Excel heads the values with an empty one
    // (verified in Excel 16.0.20625).
    const taken = new Set<string>();
    data_fields.forEach((value, position) => {
      const field_name = layout.names[layout.cache_of(value.field)] ?? "";
      const caption = value.name ?? pivotValueCaption(value.aggregation, field_name);
      const name = taken.has(caption.toLowerCase()) ? `${caption}${position + 1}` : caption;
      taken.add(name.toLowerCase());
      xml.append(data_field_xml(value, name, layout, styles));
    });
    xml.append("</dataFields>");
  }
  xml.append(chartFormatsXml(pivot, charts, areas));
  // A pivot without a style takes Excel's default; a style without a name is Excel's None.
  const style = pivot.style ?? { name: DEFAULT_PIVOT_STYLE };
  const flag = (on: boolean) => (on ? "1" : "0");
  xml.append(
    `<pivotTableStyleInfo${style.name !== undefined ? ` name="${escapeXml(encodeXstring(style.name))}"` : ""} showRowHeaders="${flag(style.rowHeaders !== false)}" showColHeaders="${flag(style.columnHeaders !== false)}" showRowStripes="${flag(style.bandedRows === true)}" showColStripes="${flag(style.bandedColumns === true)}" showLastColumn="1"/>`,
  );
  const condition_filters = condition_filters_xml(pivot, data_index, cache_of);
  if (condition_filters.length > 0) {
    xml.append(
      `<filters count="${condition_filters.length}">${condition_filters.join("")}</filters>`,
    );
  }
  // Excel 2010's settings: the output has no row for the Values field's own
  // label, as a pivot Excel builds saves it (and as Sheetwrite lays it out),
  // and Repeat All Item Labels.
  xml.append(
    `<extLst><ext uri="${PIVOT_TABLE_EXT}" xmlns:x14="${X14_NS}"><x14:pivotTableDefinition${pivot.repeatLabels === true ? ' fillDownLabelsDefault="1"' : ""} hideValuesRow="1"/></ext></extLst>`,
  );
  xml.append("</pivotTableDefinition>");
  return xml.finish();
}

interface Relationship {
  readonly type: string;
  readonly target: string;
}

/** Native pivot parts of one save, and the places that must reference them. */
export interface PivotWrite {
  /** Pivot table relationships of a worksheet; pivots have no worksheet element. */
  sheetRelationships(sheetId: string): readonly Relationship[];
  readonly workbookRelationships: readonly Relationship[];
  /** `<pivotCache>` elements for the workbook relationship ids of `workbookRelationships`. */
  pivotCaches(ids: readonly string[]): string[];
  /**
   * The output written as cells for each pivot kept in Sheetwrite metadata,
   * by pivot ID. Metadata keeps it as the pivot's saved output (see
   * `metadata_snapshot` in writer.ts).
   */
  readonly keptOutputs: ReadonlyMap<string, NonNullable<PivotDefinition["savedOutput"]>>;
  readonly overrides: readonly ContentTypeOverride[];
  readonly parts: readonly ZipPart[];
  /**
   * `sheet` with the saved output of its native pivots added as their
   * rendered cells, so applications that do not refresh still show values.
   */
  withSavedOutput(sheet: SheetSnapshot): SheetSnapshot;
  /**
   * Ids of the pivots written as native parts with their rendered cells. The
   * reader takes their saved output from those cells, so metadata need not
   * repeat it. A pivot whose saved output a cell blocks is native too, but
   * is not listed: metadata keeps its saved output.
   */
  readonly nativeIds: ReadonlySet<string>;
  /** The x14 `pivotCacheId` of each native pivot's cache, by pivot ID, which slicer caches name. */
  readonly pivotCacheIds: ReadonlyMap<string, number>;
  /**
   * The items of a native pivot's source field in its cache's order, which
   * a slicer cache's `x` indexes; undefined when the cache lists none.
   */
  cacheItems(pivotId: string, field: number): readonly CellScalar[] | undefined;
  /** The cache field name of a native pivot's source field, which slicer caches name as `sourceName`. */
  cacheFieldName(pivotId: string, field: number): string | undefined;
}

/** What a save adds to its pivots beyond their definitions. */
export interface PivotWriteInput {
  /** The current output of each pivot, written as cells for a pivot kept in metadata. */
  readonly outputs?: readonly DashboardExport[];
  /**
   * More source fields whose items each pivot's cache lists, by pivot ID: the
   * fields of the slicers connected to it, whose items index the cache's.
   */
  readonly itemizedFields?: ReadonlyMap<string, ReadonlySet<number>>;
  /**
   * The native parts of a pivot over the data model, when the save writes the
   * model as Excel's own; a reason when the pivot stays in metadata.
   */
  readonly modelPivot?: (pivot: PivotDefinition) => ModelPivotParts | string | undefined;
}

/** A pivot over the data model that the save writes as an OLAP pivot. */
interface ModelPivotPlan {
  readonly owner: SheetSnapshot;
  readonly pivot: PivotDefinition;
  readonly parts: ModelPivotParts;
}

/**
 * The indices of a field's cache `items` in its manual `order`: the listed
 * items first, in that order, then the rest as the cache lists them.
 */
function item_order(
  items: readonly CellScalar[],
  order: readonly CellScalar[] | undefined,
): number[] {
  const all = items.map((_, index) => index);
  if (order === undefined) return all;
  const listed = new Set(
    order.flatMap((entry) => {
      const at = items.findIndex((item) => samePivotItem(item, entry));
      return at < 0 ? [] : [at];
    }),
  );
  return [...listed, ...all.filter((at) => !listed.has(at))];
}

/**
 * Build the native parts of every writable pivot. Returns undefined without
 * pivots, so a workbook without pivots pays one check per sheet. Each pivot
 * reads its source cells once to name its fields and list their items.
 */
export function preparePivots(
  snapshot: WorkbookSnapshot,
  ordered: readonly SheetSnapshot[],
  styles: StylesRegistry,
  context: XlsxCodecContext,
  { outputs = [], itemizedFields: itemized_fields, modelPivot: model_pivot }: PivotWriteInput = {},
): PivotWrite | undefined {
  if (!ordered.some((sheet) => (sheet.pivots?.length ?? 0) > 0)) return undefined;

  const plans: WritePlan[] = [];
  const saved_blocks = new Map<string, CellBlock[]>();
  const kept_outputs = new Map<string, NonNullable<PivotDefinition["savedOutput"]>>();
  // A pivot kept in metadata writes its current output as cells, as Excel
  // files carry every pivot's output, so Excel shows the values.
  const keep_in_metadata = (sheet: SheetSnapshot, pivot: PivotDefinition, reason: string) => {
    const output = outputs
      .find((entry) => entry.sheet === sheet.id)
      ?.items.find((item) => item.id === pivot.id);
    emitWarning(context, {
      code: "unsupported-feature",
      message: `Pivot table ${pivot.name} was not written as a native pivot because ${reason}; ${output ? "its current values were written as cells and " : ""}it remains in Sheetwrite metadata`,
      sheet: sheet.name,
    });
    if (output === undefined) return;
    const block = output_block(pivot, output);
    const blocks = saved_blocks.get(sheet.id) ?? [];
    blocks.push(block);
    saved_blocks.set(sheet.id, blocks);
    if (block.rowCount * block.colCount <= MAX_SAVED_OUTPUT_CELLS) {
      kept_outputs.set(pivot.id, {
        rows: block.rowCount,
        cols: block.colCount,
        cells: Array.from({ length: block.rowCount * block.colCount }, (_, offset) => {
          return (
            output.cells[Math.floor(offset / block.colCount)]?.[offset % block.colCount] ?? null
          );
        }),
      });
    }
  };
  const writable: { sheet: SheetSnapshot; pivot: PivotDefinition; source: WriteSource }[] = [];
  const model_plans: ModelPivotPlan[] = [];
  for (const sheet of ordered) {
    // A dashboard's pivots stay in Sheetwrite metadata; its worksheet holds their values.
    if (sheet.kind === "dashboard") continue;
    for (const pivot of sheet.pivots ?? []) {
      const model_parts = "model" in pivot.source ? model_pivot?.(pivot) : undefined;
      if (typeof model_parts === "string") {
        keep_in_metadata(sheet, pivot, model_parts);
        continue;
      }
      if (model_parts) {
        model_plans.push({ owner: sheet, pivot, parts: model_parts });
        continue;
      }
      const source = resolve_write_source(snapshot, pivot);
      const blocker = typeof source === "string" ? source : definition_blocker(pivot, source.width);
      if (blocker !== undefined || typeof source === "string") {
        keep_in_metadata(sheet, pivot, blocker ?? "its source is missing");
        continue;
      }
      writable.push({ sheet, pivot, source });
    }
  }
  // Pivots of one source with the same groupings and calculated fields may
  // share a cache, as Excel's do, so a slicer can filter all of them. Their
  // caches list the items any of them needs, so the caches can agree.
  const share_key = (pivot: PivotDefinition) =>
    JSON.stringify([pivot.source, pivot.groups ?? [], pivot.calculatedFields ?? []]);
  const shared_items = new Map<string, Set<number>>();
  for (const { pivot } of writable) {
    const items = shared_items.get(share_key(pivot)) ?? new Set<number>();
    for (const field of own_itemized_fields(pivot)) items.add(field);
    for (const field of itemized_fields?.get(pivot.id) ?? []) items.add(field);
    shared_items.set(share_key(pivot), items);
  }
  for (const { sheet, pivot, source } of writable) {
    plans.push(new_plan(sheet, pivot, source, true, shared_items.get(share_key(pivot))));
  }
  scan_sources(plans, context);

  // Preserved opaque pivots keep their part names and cache ids; new ones avoid them.
  const taken_parts = new Set(
    (snapshot.workbook.xlsxSource?.parts ?? []).map((part) => part.name.toLowerCase()),
  );
  const taken_cache_ids = new Set(
    (snapshot.workbook.xlsxSource?.graphs ?? []).map((graph) => graph.cacheId),
  );
  let table_number = 0;
  let cache_number = 0;
  let cache_id = 0;
  const sheet_relationships = new Map<string, Relationship[]>();
  const workbook_relationships: Relationship[] = [];
  const cache_ids: number[] = [];
  const overrides: ContentTypeOverride[] = [];
  const parts: ZipPart[] = [];
  const native_ids = new Set<string>();
  const pivot_cache_ids = new Map<string, number>();
  const layouts = new Map<string, CacheLayout>();
  const written_caches = new Map<string, WrittenCache[]>();
  for (const plan of plans) {
    checkAbort(context);
    const names = field_names(plan);
    if (typeof names === "string") {
      keep_in_metadata(plan.owner, plan.pivot, names);
      continue;
    }
    for (const filter of plan.pivot.filters ?? []) {
      if (plan.fields[filter.field]?.hasFormula) {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `Pivot table ${plan.pivot.name} filters a field whose source has formulas; Excel shows new formula results that the filter does not list`,
          sheet: plan.owner.name,
        });
      }
    }
    const layout = cache_layout(plan, names);
    if (typeof layout === "string") {
      keep_in_metadata(plan.owner, plan.pivot, layout);
      continue;
    }
    layouts.set(plan.pivot.id, layout);

    do table_number += 1;
    while (taken_parts.has(`xl/pivottables/pivottable${table_number}.xml`));
    const table_part = `xl/pivotTables/pivotTable${table_number}.xml`;
    const saved_rect = saved_output_rect(plan.owner, plan.pivot);
    const saved = plan.pivot.savedOutput;
    if (saved_rect && saved) {
      const blocks = saved_blocks.get(plan.owner.id) ?? [];
      blocks.push(saved_output_block(saved, saved_rect));
      saved_blocks.set(plan.owner.id, blocks);
    }
    if (!saved || saved_rect) native_ids.add(plan.pivot.id);

    // An earlier pivot of the same source whose cache this pivot would write
    // byte for byte shares it.
    const key = share_key(plan.pivot);
    const same_source = written_caches.get(key) ?? [];
    let cache = same_source.find((earlier) => {
      const data = cache_definition_xml(plan, layout, earlier.pivotCacheId, styles, context);
      return (
        data.length === earlier.data.length &&
        data.every((byte, index) => byte === earlier.data[index])
      );
    });
    if (cache === undefined) {
      do cache_number += 1;
      while (taken_parts.has(`xl/pivotcache/pivotcachedefinition${cache_number}.xml`));
      while (taken_cache_ids.has(String(cache_id))) cache_id += 1;
      const pivot_cache_id = FIRST_PIVOT_CACHE_ID + cache_id;
      cache = {
        number: cache_number,
        cacheId: cache_id,
        pivotCacheId: pivot_cache_id,
        data: cache_definition_xml(plan, layout, pivot_cache_id, styles, context),
      };
      same_source.push(cache);
      written_caches.set(key, same_source);
      const cache_part = `xl/pivotCache/pivotCacheDefinition${cache_number}.xml`;
      parts.push({ name: cache_part, data: cache.data });
      overrides.push({ part: cache_part, contentType: PIVOT_CACHE_CONTENT });
      workbook_relationships.push({
        type: PIVOT_CACHE_REL,
        target: `pivotCache/pivotCacheDefinition${cache_number}.xml`,
      });
      cache_ids.push(cache_id);
      cache_id += 1;
    }
    pivot_cache_ids.set(plan.pivot.id, cache.pivotCacheId);
    parts.push(
      {
        name: table_part,
        data: pivot_table_xml(
          plan,
          layout,
          cache.cacheId,
          { saved: saved_rect, output: output_of(outputs, plan) },
          chartsOfPivot(snapshot, plan.pivot.id),
          styles,
          context,
        ),
      },
      {
        name: `xl/pivotTables/_rels/pivotTable${table_number}.xml.rels`,
        data: relationshipsXml(
          [
            {
              id: "rId1",
              type: PIVOT_CACHE_REL,
              target: `../pivotCache/pivotCacheDefinition${cache.number}.xml`,
            },
          ],
          context,
        ),
      },
    );
    overrides.push({ part: table_part, contentType: PIVOT_TABLE_CONTENT });
    const owned = sheet_relationships.get(plan.owner.id) ?? [];
    owned.push({ type: PIVOT_TABLE_REL, target: `../pivotTables/pivotTable${table_number}.xml` });
    sheet_relationships.set(plan.owner.id, owned);
  }
  for (const plan of model_plans) {
    do table_number += 1;
    while (taken_parts.has(`xl/pivottables/pivottable${table_number}.xml`));
    do cache_number += 1;
    while (taken_parts.has(`xl/pivotcache/pivotcachedefinition${cache_number}.xml`));
    while (taken_cache_ids.has(String(cache_id))) cache_id += 1;
    // Excel lays the pivot out from the model on load; until then, and in an
    // application without the model, its current output shows as cells.
    const output = outputs
      .find((entry) => entry.sheet === plan.owner.id)
      ?.items.find((item) => item.id === plan.pivot.id);
    if (output) {
      const blocks = saved_blocks.get(plan.owner.id) ?? [];
      blocks.push(output_block(plan.pivot, output));
      saved_blocks.set(plan.owner.id, blocks);
    }
    native_ids.add(plan.pivot.id);
    const pages = (plan.pivot.filters ?? []).filter(
      (filter) =>
        !plan.pivot.rows.includes(filter.field) && !plan.pivot.columns.includes(filter.field),
    ).length;
    const above = pages > 0 ? pages + PAGE_FILTER_GAP_ROWS : 0;
    const location = location_attributes(plan.pivot, { saved: undefined, output }, above);
    parts.push(
      {
        name: `xl/pivotCache/pivotCacheDefinition${cache_number}.xml`,
        data: TEXT_ENCODER.encode(plan.parts.cache()),
      },
      {
        name: `xl/pivotTables/pivotTable${table_number}.xml`,
        data: TEXT_ENCODER.encode(plan.parts.table(cache_id, location)),
      },
      {
        name: `xl/pivotTables/_rels/pivotTable${table_number}.xml.rels`,
        data: relationshipsXml(
          [
            {
              id: "rId1",
              type: PIVOT_CACHE_REL,
              target: `../pivotCache/pivotCacheDefinition${cache_number}.xml`,
            },
          ],
          context,
        ),
      },
    );
    overrides.push(
      {
        part: `xl/pivotCache/pivotCacheDefinition${cache_number}.xml`,
        contentType: PIVOT_CACHE_CONTENT,
      },
      { part: `xl/pivotTables/pivotTable${table_number}.xml`, contentType: PIVOT_TABLE_CONTENT },
    );
    const owned = sheet_relationships.get(plan.owner.id) ?? [];
    owned.push({ type: PIVOT_TABLE_REL, target: `../pivotTables/pivotTable${table_number}.xml` });
    sheet_relationships.set(plan.owner.id, owned);
    workbook_relationships.push({
      type: PIVOT_CACHE_REL,
      target: `pivotCache/pivotCacheDefinition${cache_number}.xml`,
    });
    cache_ids.push(cache_id);
    cache_id += 1;
  }
  if (parts.length === 0 && saved_blocks.size === 0) return undefined;

  return {
    sheetRelationships: (sheet_id) => sheet_relationships.get(sheet_id) ?? [],
    workbookRelationships: workbook_relationships,
    pivotCaches: (ids) =>
      cache_ids.map(
        (id, index) => `<pivotCache cacheId="${id}" r:id="${escapeXml(ids[index] ?? "")}"/>`,
      ),
    keptOutputs: kept_outputs,
    overrides,
    parts,
    withSavedOutput: (sheet) => {
      const blocks = saved_blocks.get(sheet.id);
      return blocks ? with_output_cells(sheet, blocks) : sheet;
    },
    nativeIds: native_ids,
    pivotCacheIds: pivot_cache_ids,
    cacheFieldName: (pivot_id, field) => {
      const layout = layouts.get(pivot_id);
      return layout?.names[layout.cache_of(field)];
    },
    cacheItems: (pivot_id, field) => {
      const layout = layouts.get(pivot_id);
      return layout?.items_of(layout.cache_of(field));
    },
  };
}
