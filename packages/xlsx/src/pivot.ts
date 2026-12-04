import type {
  CellBlock,
  CellScalar,
  CellValue,
  DashboardExport,
  DashboardItemExport,
  PivotAggregation,
  PivotDefinition,
  PivotFieldSettings,
  PivotFilter,
  PivotLabelFilter,
  PivotLabelOp,
  PivotLayout,
  PivotSort,
  PivotStyle,
  PivotValueField,
  PivotValueFilter,
  PivotValueOp,
  SheetSnapshot,
  SnapshotCell,
  WorkbookSnapshot,
} from "@sheetwrite/core";
import { cellA1, sheetNameKey, workbookTableNameKey } from "@sheetwrite/core/codec";

import { type CellRect, parseCellRect, rectA1 } from "./cell-reference.js";
import { staticCell } from "./dashboard.js";
import { isoDateSerial, MAIN_NS, RELATIONSHIPS_NS } from "./format.js";
import {
  type ContentTypeOverride,
  type OpcPackage,
  relationshipsXml,
  relationshipTypeMatches,
} from "./opc.js";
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
 * - The reader maps a pivot to a PivotDefinition only when every feature it
 *   uses maps exactly. Other pivots stay opaque parts (preservation.ts) and
 *   the reader warns.
 * - The writer emits a cache with refreshOnLoad and no records, so Excel and
 *   LibreOffice rebuild the output from the source cells when they open the
 *   file. Pivots that OOXML cannot express stay only in Sheetwrite metadata.
 */

const PIVOT_TABLE_REL = `${RELATIONSHIPS_NS}/pivotTable`;
const PIVOT_CACHE_REL = `${RELATIONSHIPS_NS}/pivotCacheDefinition`;
const PIVOT_TABLE_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
const PIVOT_CACHE_CONTENT =
  "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
/** The field index OOXML uses for the values pseudo-field on an axis. */
const VALUES_FIELD = -2;
/** Shared strings longer than this need `longText` on their cache field. */
const SHORT_TEXT_LIMIT = 255;
/** Excel 2007 format version: the oldest that refreshes a cache on load. */
const PIVOT_FORMAT_VERSION = 3;
/** Excel puts one blank row between the page filters and the pivot body. */
const PAGE_FILTER_GAP_ROWS = 1;
/** Most rendered cells kept as one pivot's saved output; core's output bound. */
const MAX_SAVED_OUTPUT_CELLS = 1_000_000;
/** Each page filter column is a label cell, a value cell and a blank separator. */
const PAGE_FILTER_COLUMN_WIDTH = 3;
const PAGE_FILTER_SEPARATOR = 1;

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

/**
 * The Label Filters and Value Filters of a pivot table's `filters` (ECMA-376
 * 18.10.1.33): caption, value and Top 10 filters. A date filter or any
 * other type is a reason the pivot is not read.
 */
function read_condition_filters(
  table: XmlElement,
): { labelFilters: PivotLabelFilter[]; valueFilters: PivotValueFilter[] } | string {
  const label_filters: PivotLabelFilter[] = [];
  const value_filters: PivotValueFilter[] = [];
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
  return { labelFilters: label_filters, valueFilters: value_filters };
}

/**
 * The `filter` elements of `pivot`'s Label Filters and Value Filters, each
 * with the `autoFilter` Excel reads it from. `data_index` maps a value field
 * to its data field; a filter on a measure has none and is not written.
 */
function condition_filters_xml(
  pivot: PivotDefinition,
  data_index: (value_field: number) => number | undefined,
): string[] {
  const elements: string[] = [];
  const custom = (operator: string | undefined, value: string | number): string =>
    `<customFilter${operator ? ` operator="${operator}"` : ""} val="${escapeXml(encodeXstring(String(value)))}"/>`;
  const element = (field: number, type: string, attributes: string, inner: string): void => {
    elements.push(
      `<filter fld="${field}" type="${type}" evalOrder="-1" id="${elements.length + 1}"${attributes}><autoFilter ref="A1"><filterColumn colId="0">${inner}</filterColumn></autoFilter></filter>`,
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

/** Excel's pivot item order: numbers, text, logical values, then blanks. */
function scalar_rank(value: CellScalar): number {
  if (typeof value === "number") return 0;
  if (typeof value === "string") return 1;
  if (typeof value === "boolean") return 2;
  return 3;
}

function compare_scalars(left: CellScalar, right: CellScalar): number {
  const rank = scalar_rank(left) - scalar_rank(right);
  if (rank !== 0) return rank;
  if (typeof left === "number" && typeof right === "number") return left - right;
  if (typeof left === "string" && typeof right === "string") {
    const folded = left.toLowerCase().localeCompare(right.toLowerCase());
    return folded !== 0 ? folded : left.localeCompare(right);
  }
  return Number(left) - Number(right);
}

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

interface ReadPivot {
  readonly pivot: PivotDefinition;
  /** The pivot body from its anchor, as the producing application rendered it. */
  readonly body: CellRect;
  /** Cells the producing application rendered; after import, Sheetwrite's engine owns them. */
  readonly output: readonly CellRect[];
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
  cache_fields: readonly XmlElement[],
): Pick<PivotDefinition, "itemNames" | "collapsed"> | string {
  const item_names: NonNullable<PivotDefinition["itemNames"]> = [];
  const collapsed: NonNullable<PivotDefinition["collapsed"]> = [];
  for (const field of axis_fields) {
    const pivot_field = field_at(field);
    const cache_field = cache_fields[field];
    if (!pivot_field || !cache_field) continue;
    const shared = xmlChild(cache_field, "sharedItems")?.children ?? [];
    const folded: CellScalar[] = [];
    for (const item of xmlChildren(xmlChild(pivot_field, "items") ?? pivot_field, "item")) {
      const name = xmlAttribute(item, "n");
      const is_folded = xmlAttribute(item, "sd") === "0";
      if (name === undefined && !is_folded) continue;
      const cached = shared[Number(xmlAttribute(item, "x"))];
      const value = cached ? shared_item_value(cached) : undefined;
      if (value === undefined) return "it names an item Sheetwrite cannot represent";
      if (name !== undefined) item_names.push({ field, item: value, name: decodeXstring(name) });
      if (is_folded) folded.push(value);
    }
    if (folded.length > 0) collapsed.push({ field, items: folded });
  }
  return {
    ...(item_names.length > 0 ? { itemNames: item_names } : {}),
    ...(collapsed.length > 0 ? { collapsed } : {}),
  };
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
  if (
    cache_fields.some(
      (field) =>
        xmlAttribute(field, "formula") !== undefined ||
        xmlAttribute(field, "databaseField") === "0" ||
        xmlChild(field, "fieldGroup") !== undefined,
    )
  ) {
    return "it uses calculated or grouped fields";
  }
  const pivot_fields = xmlChildren(xmlChild(table, "pivotFields") ?? table, "pivotField");
  if (cache_fields.length !== width || pivot_fields.length !== width) {
    return "its fields do not match its source";
  }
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

  const values: PivotValueField[] = [];
  for (const [index, data] of data_elements.entries()) {
    const show_as = xmlAttribute(data, "showDataAs");
    if (show_as !== undefined && show_as !== "normal") return `it shows values as ${show_as}`;
    const subtotal = xmlAttribute(data, "subtotal") ?? "sum";
    const aggregation = AGGREGATION_BY_SUBTOTAL.get(subtotal);
    if (!aggregation) return `it uses the ${subtotal} summary`;
    const caption = xmlAttribute(data, "name");
    const format_id = xmlAttribute(data, "numFmtId");
    const format = format_id === undefined ? undefined : number_format(Number(format_id));
    values.push({
      field: value_fields[index] ?? 0,
      aggregation,
      ...(caption !== undefined ? { name: decodeXstring(caption) } : {}),
      ...(format !== undefined ? { numberFormat: format } : {}),
    });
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
    (left, right) => left - right,
  )) {
    const pivot_field = field_at(field);
    const cache_field = cache_fields[field];
    if (!pivot_field || !cache_field) return "it names a field outside its source";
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
    const shared = xmlChild(cache_field, "sharedItems")?.children ?? [];
    const shared_kept =
      kept === null ? shared : kept.map((item) => shared[Number(xmlAttribute(item, "x"))]);
    const keep: CellScalar[] = [];
    for (const shared_item of shared_kept) {
      const value = shared_item ? shared_item_value(shared_item) : undefined;
      if (value === undefined) return "its filter keeps an item Sheetwrite cannot represent";
      keep.push(value);
    }
    if (keep.length === 0) return "it filters out every value";
    filters.push({ field, values: keep.sort(compare_scalars) });
  }

  const sort: PivotSort[] = [];
  for (const [axis, fields] of [
    ["rows", rows],
    ["columns", columns],
  ] as const) {
    for (const field of fields) {
      const pivot_field = field_at(field);
      if (!pivot_field) continue;
      if (xmlChild(pivot_field, "autoSortScope")) return "it sorts by values";
      const sort_type = xmlAttribute(pivot_field, "sortType");
      if (sort_type === "descending") {
        sort.push({ axis, field, descending: true });
      } else if (sort_type === undefined || sort_type === "manual") {
        // A definition cannot keep a custom item order. Only accept Excel's
        // manual order when it already agrees with the ascending default.
        const cache_field = cache_fields[field];
        const shared = cache_field ? xmlChild(cache_field, "sharedItems")?.children : undefined;
        const items = xmlChildren(xmlChild(pivot_field, "items") ?? pivot_field, "item").filter(
          (item) => xmlAttribute(item, "t") === undefined,
        );
        let previous: CellScalar | undefined;
        for (const item of items) {
          const cached = shared?.[Number(xmlAttribute(item, "x"))];
          const current = cached ? shared_item_value(cached) : undefined;
          if (
            current === undefined ||
            (previous !== undefined && compare_scalars(previous, current) > 0)
          ) {
            return "it uses a manual item order";
          }
          previous = current;
        }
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
      entry = { field };
      settings.set(field, entry);
    }
    return entry;
  };
  if (!all_hidden) for (const field of hidden_subtotals) setting(field).subtotals = "none";
  if (!all_bottom) for (const field of bottom_subtotals) setting(field).subtotalsAtTop = false;
  for (const [index, field] of rows.entries()) {
    if (forms[index] !== layout) setting(field).layout = forms[index];
  }
  for (const field of [...axis_fields, ...pages]) {
    const pivot_field = field_at(field);
    const caption = pivot_field ? xmlAttribute(pivot_field, "name") : undefined;
    if (caption !== undefined) setting(field).name = decodeXstring(caption);
    if (pivot_field && xmlBoolean(xmlAttribute(pivot_field, "insertBlankRow"))) {
      setting(field).blankRowAfter = true;
    }
    if (pivot_field && xmlBoolean(xmlAttribute(pivot_field, "insertPageBreak"))) {
      setting(field).pageBreakAfter = true;
    }
  }
  const items = item_settings(axis_fields, field_at, cache_fields);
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
  return {
    pivot: {
      id: "",
      name,
      source,
      anchor: { row: anchor_row, col: body.c0 },
      rows,
      columns,
      values,
      ...(filters.length > 0 ? { filters } : {}),
      ...(condition_filters.labelFilters.length > 0
        ? { labelFilters: condition_filters.labelFilters }
        : {}),
      ...(condition_filters.valueFilters.length > 0
        ? { valueFilters: condition_filters.valueFilters }
        : {}),
      ...(sort.length > 0 ? { sort } : {}),
      // OOXML colGrandTotals is the bottom total row; rowGrandTotals the right total column.
      ...(col_grand_totals !== undefined && !xmlBoolean(col_grand_totals)
        ? { rowTotals: false }
        : {}),
      ...(row_grand_totals !== undefined && !xmlBoolean(row_grand_totals)
        ? { columnTotals: false }
        : {}),
      ...(all_hidden ? { subtotals: false } : all_bottom ? { subtotals: "bottom" as const } : {}),
      ...(layout !== "compact" ? { layout } : {}),
      ...(settings.size > 0 ? { fields: [...settings.values()] } : {}),
      ...(values_on_rows ? { valuesOnRows: true } : {}),
      ...(values_position !== undefined && values_position < values_axis.length
        ? { valuesPosition: values_position }
        : {}),
      ...table_captions(table),
      ...items,
      ...(enable_drill !== undefined && !xmlBoolean(enable_drill)
        ? { enableShowDetails: false }
        : {}),
      ...style_of(xmlChild(table, "pivotTableStyleInfo")),
      ...(autofits ? {} : { autofitColumns: false }),
      ...(preserves ? {} : { preserveFormatting: false }),
    },
    body,
    output,
  };
}

/** Excel's default PivotTable style, which a pivot without `style` takes. */
const DEFAULT_PIVOT_STYLE = "PivotStyleLight16";

/**
 * The `style` of a pivot from its `pivotTableStyleInfo`; none for Excel's
 * default style with its default options, which a definition leaves out.
 * The options are OOXML booleans without a default, so an absent one is off.
 */
function style_of(info: XmlElement | undefined): { style?: PivotStyle } {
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
  const source = pivot.source;
  if ("model" in source) {
    return snapshot.sheets.some((sheet) =>
      sheet.tables?.some((table) => table.id === source.model.table),
    );
  }
  if ("table" in source) {
    return snapshot.sheets.some((sheet) =>
      sheet.tables?.some((table) => table.id === source.table),
    );
  }
  return snapshot.sheets.some((sheet) => sheet.id === source.range.sheet);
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
}

/**
 * Map the native pivot tables of each sheet onto `sheet.pivots` and return the
 * pivot parts the snapshot now models, which opaque preservation must skip.
 * Sidecar metadata restores ids, and pivots the writer could not emit natively.
 */
export async function readPivots(
  packageFile: OpcPackage,
  { snapshot, sheetParts, metadata, extendSheet, numberFormat }: PivotReadInput,
  context: XlsxCodecContext,
): Promise<ReadonlySet<string>> {
  const modelled = new Set<string>();
  const caches = new Map<string, XmlElement | undefined>();
  const cache_users = new Map<string, { tables: number; modelled: number }>();
  const used_ids = new Set<string>();

  for (const [order, sheet] of snapshot.sheets.entries()) {
    // A dashboard's pivots come from metadata, and its worksheet has no native pivot.
    if (sheet.kind === "dashboard") continue;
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
            ? pivot_from_xml(table, cache, snapshot, numberFormat)
            : "its XML could not be read";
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
      pivots.push({
        ...read.pivot,
        id: meta?.id ?? `xlsx-pivot-${order + 1}-${pivots.length + 1}`,
        ...(saved_output ? { savedOutput: saved_output } : {}),
      });
      // Kept output is blocked by the anchor cell, which is user data.
      if (!kept_output) output.push(...read.output);
    }

    // A natively writable pivot missing from the file was deleted in another
    // application; only pivots the writer kept in metadata come back from it.
    for (const meta of meta_pivots) {
      if (matched.has(meta) || native_write_blocker(snapshot, meta, context) === undefined)
        continue;
      const restored = structuredClone(meta);
      if (!source_exists(snapshot, restored))
        restored.source = { ...restored.source, invalid: true };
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

  // A cache stays opaque while any pivot table that shares it stays opaque.
  for (const [cache_part, users] of cache_users) {
    if (users.modelled === users.tables) modelled.add(cache_part);
  }
  return modelled;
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
  const fields = [
    ...pivot.rows,
    ...pivot.columns,
    ...values.map((value) => value.field),
    ...(pivot.filters ?? []).map((filter) => filter.field),
    ...(pivot.sort ?? []).map((sort) => sort.field),
  ];
  if (fields.some((field) => !Number.isInteger(field) || field < 0 || field >= width)) {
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

  /** `CT_SharedItems` attributes; each default is written only when it is false. */
  attributes(): string {
    const kinds = Number(this.hasString) + Number(this.hasNumber) + Number(this.hasBoolean);
    const attributes: string[] = [];
    if (!this.hasString && !this.hasBlank && !this.hasBoolean && !this.hasFormula) {
      attributes.push('containsSemiMixedTypes="0"');
    }
    if (!this.hasString && !this.hasFormula) attributes.push('containsString="0"');
    if (this.hasBlank) attributes.push('containsBlank="1"');
    if (kinds > 1) attributes.push('containsMixedTypes="1"');
    if (this.hasNumber) {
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

function new_plan(
  owner: SheetSnapshot,
  pivot: PivotDefinition,
  source: WriteSource,
  with_fields: boolean,
): WritePlan {
  const itemized = new Set([
    ...pivot.rows,
    ...pivot.columns,
    ...(pivot.filters ?? []).map((filter) => filter.field),
  ]);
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

  // Excel numbers repeated headers ("Region", "Region2") to keep cache field names unique.
  const seen = new Set<string>();
  return names.map((header) => {
    let name = header;
    for (let suffix = 2; seen.has(workbookTableNameKey(name)); suffix++)
      name = `${header}${suffix}`;
    seen.add(workbookTableNameKey(name));
    return name;
  });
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
  const plan = new_plan(source.sheet, pivot, source, false);
  scan_sources([plan], context);
  const names = field_names(plan);
  return typeof names === "string" ? names : undefined;
}

function shared_item_xml(value: CellScalar): string {
  if (value === null) return "<m/>";
  if (typeof value === "string") return `<s v="${escapeXml(encodeXstring(value))}"/>`;
  if (typeof value === "boolean") return `<b v="${value ? 1 : 0}"/>`;
  return `<n v="${value}"/>`;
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
  names: readonly string[],
  styles: StylesRegistry,
  context: XlsxCodecContext,
): Uint8Array {
  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  // saveData="0" declares that no records part exists; refreshOnLoad makes
  // the reading application rebuild the cache and the output from the source.
  xml.append(
    `<pivotCacheDefinition xmlns="${MAIN_NS}" saveData="0" refreshOnLoad="1" createdVersion="${PIVOT_FORMAT_VERSION}" refreshedVersion="${PIVOT_FORMAT_VERSION}" minRefreshableVersion="${PIVOT_FORMAT_VERSION}">`,
  );
  xml.append(
    `<cacheSource type="worksheet"><worksheetSource ${plan.source.reference}/></cacheSource>`,
  );
  xml.append(`<cacheFields count="${names.length}">`);
  for (const [field, name] of names.entries()) {
    const stats = plan.fields[field];
    const format = field_number_format(plan, field);
    const format_id = format === undefined ? 0 : styles.numberFormatId(format);
    xml.append(`<cacheField name="${escapeXml(encodeXstring(name))}" numFmtId="${format_id}">`);
    if (stats?.items) {
      xml.append(`<sharedItems${stats.attributes()} count="${stats.items.length}">`);
      for (const value of stats.items) xml.append(shared_item_xml(value));
      xml.append("</sharedItems>");
    } else xml.append(`<sharedItems${stats?.attributes() ?? ""}/>`);
    xml.append("</cacheField>");
  }
  xml.append("</cacheFields></pivotCacheDefinition>");
  return xml.finish();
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

function pivot_table_xml(
  plan: WritePlan,
  cache_id: number,
  saved_rect: CellRect | undefined,
  styles: StylesRegistry,
  context: XlsxCodecContext,
): Uint8Array {
  const { pivot } = plan;
  // Each field's Field Settings over the pivot-wide Design settings.
  const settings_of = new Map((pivot.fields ?? []).map((settings) => [settings.field, settings]));
  const compact = (pivot.layout ?? "compact") === "compact";
  const form_of = (field: number): PivotLayout =>
    settings_of.get(field)?.layout ?? pivot.layout ?? "compact";
  const subtotal_of = (field: number): boolean => {
    const setting = settings_of.get(field)?.subtotals;
    return setting !== undefined ? setting === "automatic" : pivot.subtotals !== false;
  };
  const top_of = (field: number): boolean =>
    settings_of.get(field)?.subtotalsAtTop ?? pivot.subtotals !== "bottom";
  const rows = new Set(pivot.rows);
  const columns = new Set(pivot.columns);
  const data_fields = implicit_values(pivot);
  const values = new Set(data_fields.map((value) => value.field));
  const filters = new Map((pivot.filters ?? []).map((filter) => [filter.field, filter]));
  const pages = [...filters.keys()].filter((field) => !rows.has(field) && !columns.has(field));
  const page_set = new Set(pages);
  const descending = new Set(
    (pivot.sort ?? [])
      .filter((sort) => sort.descending && (sort.axis === "rows" ? rows : columns).has(sort.field))
      .map((sort) => sort.field),
  );

  const xml = new XmlBuffer(context);
  xml.append('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>');
  const options = [
    pivot.autofitColumns === false ? "" : ' useAutoFormatting="1"',
    pivot.preserveFormatting === false ? ' preserveFormatting="0"' : "",
    pivot.enableShowDetails === false ? ' enableDrill="0"' : "",
    compact ? "" : ' compact="0" compactData="0"',
    pivot.columnTotals === false ? ' rowGrandTotals="0"' : "",
    pivot.rowTotals === false ? ' colGrandTotals="0"' : "",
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
    `<pivotTableDefinition xmlns="${MAIN_NS}" name="${escapeXml(encodeXstring(pivot.name))}" cacheId="${cache_id}" dataCaption="Values" createdVersion="${PIVOT_FORMAT_VERSION}" updatedVersion="${PIVOT_FORMAT_VERSION}" minRefreshableVersion="${PIVOT_FORMAT_VERSION}" itemPrintTitles="1" outline="1" outlineData="1"${options}>`,
  );
  // Saved output is written as the rendered cells, so the location covers
  // them; otherwise a one-cell location, and the reading application lays the
  // output out on refresh. That location is Excel's report body: the report
  // filter rows and the blank row below them sit above it, where
  // Sheetwrite's anchor starts.
  const above = pages.length > 0 ? pages.length + PAGE_FILTER_GAP_ROWS : 0;
  const anchor =
    saved_rect && saved_rect.r1 >= saved_rect.r0 + above
      ? rectA1({ ...saved_rect, r0: saved_rect.r0 + above })
      : cellA1(pivot.anchor.row + above, pivot.anchor.col);
  xml.append(
    `<location ref="${anchor}" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"${pages.length > 0 ? ` rowPageCount="${pages.length}" colPageCount="1"` : ""}/>`,
  );

  xml.append(`<pivotFields count="${plan.source.width}">`);
  for (let field = 0; field < plan.source.width; field++) {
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
    const attributes = [
      settings?.name !== undefined ? ` name="${escapeXml(encodeXstring(settings.name))}"` : "",
      axis,
      values.has(field) ? ' dataField="1"' : "",
      form === "tabular" ? ' compact="0" outline="0"' : form === "outline" ? ' compact="0"' : "",
      page_set.has(field) && filter ? ' multipleItemSelectionAllowed="1"' : "",
      ' showAll="0"',
      on_axis ? ` sortType="${descending.has(field) ? "descending" : "ascending"}"` : "",
      on_axis && !subtotal_of(field) ? ' defaultSubtotal="0"' : "",
      on_axis && !top_of(field) ? ' subtotalTop="0"' : "",
      (settings?.blankRowAfter ?? pivot.blankRows) ? ' insertBlankRow="1"' : "",
      settings?.pageBreakAfter ? ' insertPageBreak="1"' : "",
    ].join("");
    const items = axis ? plan.fields[field]?.items : undefined;
    if (!items) {
      xml.append(`<pivotField${attributes}/>`);
      continue;
    }
    const keep = filter ? new Set(filter.values) : undefined;
    const order = items.map((_, index) => index);
    order.sort((left, right) => compare_scalars(items[left] ?? null, items[right] ?? null));
    const with_default = subtotal_of(field) || page_set.has(field);
    const collapsed = pivot.collapsed?.find((entry) => entry.field === field);
    xml.append(`<pivotField${attributes}><items count="${items.length + Number(with_default)}">`);
    for (const index of order) {
      const item = items[index] ?? null;
      const hidden = keep !== undefined && !keep.has(item);
      const name = pivot.itemNames?.find(
        (entry) => entry.field === field && compare_scalars(entry.item, item) === 0,
      )?.name;
      const folded =
        collapsed !== undefined &&
        collapsed.all !==
          (collapsed.items ?? []).some((entry) => compare_scalars(entry, item) === 0);
      xml.append(
        `<item${name !== undefined ? ` n="${escapeXml(encodeXstring(name))}"` : ""} x="${index}"${hidden ? ' h="1"' : ""}${folded ? ' sd="0"' : ""}/>`,
      );
    }
    if (with_default) xml.append('<item t="default"/>');
    xml.append("</items></pivotField>");
  }
  xml.append("</pivotFields>");

  // Σ Values is a row or column field with two or more values, at its position.
  const with_values = (fields: readonly number[], on_axis: boolean): number[] => {
    if (!on_axis || pivot.values.length < 2) return [...fields];
    const at = Math.min(pivot.valuesPosition ?? fields.length, fields.length);
    return [...fields.slice(0, at), VALUES_FIELD, ...fields.slice(at)];
  };
  const row_fields = with_values(pivot.rows, pivot.valuesOnRows === true);
  if (row_fields.length > 0) {
    xml.append(`<rowFields count="${row_fields.length}">`);
    for (const field of row_fields) xml.append(`<field x="${field}"/>`);
    xml.append("</rowFields>");
  }
  const column_fields = with_values(pivot.columns, pivot.valuesOnRows !== true);
  if (column_fields.length > 0) {
    xml.append(`<colFields count="${column_fields.length}">`);
    for (const field of column_fields) xml.append(`<field x="${field}"/>`);
    xml.append("</colFields>");
  }
  if (pages.length > 0) {
    xml.append(`<pageFields count="${pages.length}">`);
    for (const field of pages) xml.append(`<pageField fld="${field}" hier="-1"/>`);
    xml.append("</pageFields>");
  }
  if (data_fields.length > 0) {
    xml.append(`<dataFields count="${data_fields.length}">`);
    for (const value of data_fields) {
      const subtotal = SUBTOTAL_BY_AGGREGATION.get(value.aggregation) ?? "sum";
      xml.append(
        `<dataField${value.name !== undefined ? ` name="${escapeXml(encodeXstring(value.name))}"` : ""} fld="${value.field}"${subtotal === "sum" ? "" : ` subtotal="${subtotal}"`} baseField="0" baseItem="0"${value.numberFormat ? ` numFmtId="${styles.numberFormatId(value.numberFormat)}"` : ""}/>`,
      );
    }
    xml.append("</dataFields>");
  }
  // A pivot without a style takes Excel's default; a style without a name is Excel's None.
  const style = pivot.style ?? { name: DEFAULT_PIVOT_STYLE };
  const flag = (on: boolean) => (on ? "1" : "0");
  xml.append(
    `<pivotTableStyleInfo${style.name !== undefined ? ` name="${escapeXml(encodeXstring(style.name))}"` : ""} showRowHeaders="${flag(style.rowHeaders !== false)}" showColHeaders="${flag(style.columnHeaders !== false)}" showRowStripes="${flag(style.bandedRows === true)}" showColStripes="${flag(style.bandedColumns === true)}" showLastColumn="1"/>`,
  );
  // A value field's data field skips the measures before it.
  const condition_filters = condition_filters_xml(pivot, (value_field) => {
    const value = pivot.values[value_field];
    return value && "field" in value
      ? pivot.values.slice(0, value_field).filter((candidate) => "field" in candidate).length
      : undefined;
  });
  if (condition_filters.length > 0) {
    xml.append(
      `<filters count="${condition_filters.length}">${condition_filters.join("")}</filters>`,
    );
  }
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
  outputs: readonly DashboardExport[] = [],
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
  for (const sheet of ordered) {
    // A dashboard's pivots stay in Sheetwrite metadata; its worksheet holds their values.
    if (sheet.kind === "dashboard") continue;
    for (const pivot of sheet.pivots ?? []) {
      const source = resolve_write_source(snapshot, pivot);
      const blocker = typeof source === "string" ? source : definition_blocker(pivot, source.width);
      if (blocker !== undefined || typeof source === "string") {
        keep_in_metadata(sheet, pivot, blocker ?? "its source is missing");
        continue;
      }
      plans.push(new_plan(sheet, pivot, source, true));
    }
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
  for (const plan of plans) {
    checkAbort(context);
    const names = field_names(plan);
    if (typeof names === "string") {
      keep_in_metadata(plan.owner, plan.pivot, names);
      continue;
    }
    for (const filter of plan.pivot.filters ?? []) {
      const stats = plan.fields[filter.field];
      if (!stats) continue;
      // Kept values become items, so the saved filter lists every one of them.
      for (const value of filter.values) stats.noteValue(value);
      if (stats.hasFormula) {
        emitWarning(context, {
          code: "unsupported-feature",
          message: `Pivot table ${plan.pivot.name} filters a field whose source has formulas; Excel shows new formula results that the filter does not list`,
          sheet: plan.owner.name,
        });
      }
    }
    for (const stats of plan.fields) {
      const data_rows = Math.max(0, plan.source.lastRow - plan.source.firstRow + 1);
      if (stats.items && stats.filled < data_rows) stats.noteValue(null);
    }

    do table_number += 1;
    while (taken_parts.has(`xl/pivottables/pivottable${table_number}.xml`));
    do cache_number += 1;
    while (taken_parts.has(`xl/pivotcache/pivotcachedefinition${cache_number}.xml`));
    while (taken_cache_ids.has(String(cache_id))) cache_id += 1;

    const table_part = `xl/pivotTables/pivotTable${table_number}.xml`;
    const cache_part = `xl/pivotCache/pivotCacheDefinition${cache_number}.xml`;
    const saved_rect = saved_output_rect(plan.owner, plan.pivot);
    const saved = plan.pivot.savedOutput;
    if (saved_rect && saved) {
      const blocks = saved_blocks.get(plan.owner.id) ?? [];
      blocks.push(saved_output_block(saved, saved_rect));
      saved_blocks.set(plan.owner.id, blocks);
    }
    if (!saved || saved_rect) native_ids.add(plan.pivot.id);
    parts.push(
      { name: cache_part, data: cache_definition_xml(plan, names, styles, context) },
      { name: table_part, data: pivot_table_xml(plan, cache_id, saved_rect, styles, context) },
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
      { part: cache_part, contentType: PIVOT_CACHE_CONTENT },
      { part: table_part, contentType: PIVOT_TABLE_CONTENT },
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
      return blocks ? { ...sheet, cells: [...sheet.cells, ...blocks] } : sheet;
    },
    nativeIds: native_ids,
  };
}
