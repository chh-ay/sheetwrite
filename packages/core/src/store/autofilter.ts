// Excel's AutoFilter: the filtered range of a sheet, how its custom
// conditions read as COUNTIF criteria, and which dates its dynamic date
// filters keep.

import { dateToSerial } from "../date-serial.js";
import type {
  ColumnFilter,
  CustomColumnFilter,
  DynamicDateFilter,
  FilterCondition,
} from "../types/cell.js";
import type { AutoFilter, Sheet } from "../types/document.js";
import type { WorkbookTable, WorkbookTableXmlElement } from "../types/table.js";

const COMPARISON_PREFIX = {
  eq: "=",
  neq: "<>",
  gt: ">",
  gte: ">=",
  lt: "<",
  lte: "<=",
} as const;

/**
 * The COUNTIF criterion a condition matches as, which is also how Excel's
 * custom filter dialog reads it: "begins with ab" is `=ab*`. Wildcards the
 * user types stay wildcards, as in Excel.
 */
export function conditionCriterion(condition: FilterCondition): string {
  const value = String(condition.value);
  switch (condition.op) {
    case "beginsWith":
      return `=${value}*`;
    case "endsWith":
      return `=*${value}`;
    case "contains":
      return `=*${value}*`;
    case "notContains":
      return `<>*${value}*`;
    default:
      return `${COMPARISON_PREFIX[condition.op]}${value}`;
  }
}

/** The comparisons a custom filter condition can make. */
const FILTER_CONDITION_OPS: readonly FilterCondition["op"][] = [
  "eq",
  "neq",
  "gt",
  "gte",
  "lt",
  "lte",
  "beginsWith",
  "endsWith",
  "contains",
  "notContains",
];

const TEXT_ONLY_OPS: ReadonlySet<FilterCondition["op"]> = new Set([
  "beginsWith",
  "endsWith",
  "contains",
  "notContains",
]);

/** Whether a condition has a known comparison and a value it can compare. */
export function validFilterCondition(condition: {
  readonly op: unknown;
  readonly value: unknown;
}): boolean {
  const op = FILTER_CONDITION_OPS.find((candidate) => candidate === condition.op);
  if (op === undefined) return false;
  if (typeof condition.value === "string") return true;
  return (
    typeof condition.value === "number" &&
    Number.isFinite(condition.value) &&
    !TEXT_ONLY_OPS.has(op)
  );
}

/** Whether a custom filter has one or two valid conditions and a known join. */
export function validCustomFilter(filter: CustomColumnFilter): boolean {
  return (
    (filter.join === "and" || filter.join === "or") &&
    Array.isArray(filter.conditions) &&
    filter.conditions.length >= 1 &&
    filter.conditions.length <= 2 &&
    filter.conditions.every(validFilterCondition)
  );
}

/** Excel's dynamic date filters, by their XLSX `dynamicFilter` names. */
export const DYNAMIC_DATE_FILTERS: ReadonlySet<string> = new Set<DynamicDateFilter>([
  "tomorrow",
  "today",
  "yesterday",
  "nextWeek",
  "thisWeek",
  "lastWeek",
  "nextMonth",
  "thisMonth",
  "lastMonth",
  "nextQuarter",
  "thisQuarter",
  "lastQuarter",
  "nextYear",
  "thisYear",
  "lastYear",
  "yearToDate",
  "Q1",
  "Q2",
  "Q3",
  "Q4",
  "M1",
  "M2",
  "M3",
  "M4",
  "M5",
  "M6",
  "M7",
  "M8",
  "M9",
  "M10",
  "M11",
  "M12",
]);

/** Whether `name` is one of Excel's dynamic date filters, as an XLSX file may name it. */
export function isDynamicDateFilter(name: string): name is DynamicDateFilter {
  return DYNAMIC_DATE_FILTERS.has(name);
}

const DAYS_IN_WEEK = 7;
const MONTHS_IN_QUARTER = 3;
const MONTHS_IN_YEAR = 12;

/**
 * What a dynamic date filter keeps, on the local calendar day of `now` as
 * Excel reads the computer's clock: the serials `[start, end)` of a span
 * relative to that day, or the months (1 to 12) of a period of any year.
 */
export function dynamicDateSpan(
  type: DynamicDateFilter,
  now: Date,
): { readonly start: number; readonly end: number } | { readonly months: readonly number[] } {
  const year = now.getFullYear();
  const month = now.getMonth();
  const day = now.getDate();
  // Date.UTC carries a day or month past its end into the next one.
  const serial = (at_month: number, at_day: number) =>
    dateToSerial(new Date(Date.UTC(year, at_month, at_day)));
  const days = (offset: number, length: number) => ({
    start: serial(month, day + offset),
    end: serial(month, day + offset + length),
  });
  const months = (first: number, length: number) => ({
    start: serial(first, 1),
    end: serial(first + length, 1),
  });
  const week_start = -now.getDay();
  const quarter_start = month - (month % MONTHS_IN_QUARTER);
  switch (type) {
    case "yesterday":
      return days(-1, 1);
    case "today":
      return days(0, 1);
    case "tomorrow":
      return days(1, 1);
    case "lastWeek":
      return days(week_start - DAYS_IN_WEEK, DAYS_IN_WEEK);
    case "thisWeek":
      return days(week_start, DAYS_IN_WEEK);
    case "nextWeek":
      return days(week_start + DAYS_IN_WEEK, DAYS_IN_WEEK);
    case "lastMonth":
      return months(month - 1, 1);
    case "thisMonth":
      return months(month, 1);
    case "nextMonth":
      return months(month + 1, 1);
    case "lastQuarter":
      return months(quarter_start - MONTHS_IN_QUARTER, MONTHS_IN_QUARTER);
    case "thisQuarter":
      return months(quarter_start, MONTHS_IN_QUARTER);
    case "nextQuarter":
      return months(quarter_start + MONTHS_IN_QUARTER, MONTHS_IN_QUARTER);
    case "lastYear":
      return months(-MONTHS_IN_YEAR, MONTHS_IN_YEAR);
    case "thisYear":
      return months(0, MONTHS_IN_YEAR);
    case "nextYear":
      return months(MONTHS_IN_YEAR, MONTHS_IN_YEAR);
    case "yearToDate":
      return { start: serial(0, 1), end: serial(month, day + 1) };
    default: {
      // Q1 to Q4 and M1 to M12: the months of the period, in any year.
      const index = Number(type.slice(1));
      if (type.startsWith("M")) return { months: [index] };
      const first = (index - 1) * MONTHS_IN_QUARTER + 1;
      return { months: [first, first + 1, first + 2] };
    }
  }
}

/** The data rows an AutoFilter filters: those of its range below the header. */
export function autoFilterBody(autoFilter: AutoFilter): { start: number; end: number } {
  return { start: autoFilter.range.start.row + 1, end: autoFilter.range.end.row };
}

/**
 * Whether a table filters its rows: it has an AutoFilter and a header row to
 * show the buttons on, as Excel's tables do.
 */
function table_filters(table: WorkbookTable): boolean {
  return table.headerRow && table.autoFilter !== undefined;
}

/** A table's AutoFilter with no rules of its own: Data › Filter turns it on. */
export const EMPTY_TABLE_AUTO_FILTER: WorkbookTableXmlElement = {
  name: "autoFilter",
  attributes: {},
  text: "",
  children: [],
};

/** Whether a table hides rows: it filters, and a column has a filter. */
export function tableHidesRows(table: WorkbookTable): boolean {
  return table_filters(table) && table.columns.some((column) => column.filter !== undefined);
}

/**
 * Drop the column filters of a table that doesn't filter: they go with its
 * AutoFilter or its header row, as Excel clears a filter it turns off.
 */
export function dropInactiveTableFilters(table: WorkbookTable): void {
  if (table_filters(table)) return;
  for (const column of table.columns) delete column.filter;
}

/** Excel's flag on a table AutoFilter's `filterColumn` that hides its button. */
const HIDDEN_BUTTON = "hiddenButton";

/**
 * The sheet columns of `table` whose filter button is hidden: Excel saves
 * Table Design › Filter Button off as `hiddenButton="1"` on each column's
 * `filterColumn`, and keeps the filters (verified in Excel 16.0.20625).
 */
export function tableHiddenButtons(table: WorkbookTable): Set<number> {
  const hidden = new Set<number>();
  for (const child of table.autoFilter?.children ?? []) {
    if (child.name === "filterColumn" && child.attributes[HIDDEN_BUTTON] === "1") {
      hidden.add(table.range.start.col + Number(child.attributes.colId));
    }
  }
  return hidden;
}

/**
 * `autoFilter` with every one of `count` columns' button shown or hidden, as
 * Table Design › Filter Button sets them. A `filterColumn` that only carried
 * the flag goes when the button shows again.
 */
export function withTableFilterButtons(
  autoFilter: WorkbookTableXmlElement,
  count: number,
  shown: boolean,
): WorkbookTableXmlElement {
  const others = autoFilter.children.filter((child) => child.name !== "filterColumn");
  const columns = new Map(
    autoFilter.children
      .filter((child) => child.name === "filterColumn")
      .map((child) => [Number(child.attributes.colId), child] as const),
  );
  const flagged: WorkbookTableXmlElement[] = [];
  for (let col_id = 0; col_id < count; col_id++) {
    const kept = columns.get(col_id);
    const { [HIDDEN_BUTTON]: _hidden, ...attributes } = kept?.attributes ?? { colId: `${col_id}` };
    const element = { name: "filterColumn", text: "", children: [], ...kept, attributes };
    if (!shown) flagged.push({ ...element, attributes: { ...attributes, [HIDDEN_BUTTON]: "1" } });
    else if (element.children.length > 0 || Object.keys(attributes).length > 1) {
      flagged.push(element);
    }
  }
  return { ...autoFilter, children: [...flagged, ...others] };
}

/**
 * One AutoFilter and its column filters: the worksheet's, or a table's. A
 * scope's filters hide rows of its own body only; a row any scope hides is
 * hidden, as in Excel.
 */
export interface FilterScope {
  /**
   * The AutoFilter, whose range's first row shows the filter buttons. The
   * worksheet may have filters without one (set through the API); they
   * filter every row, and no buttons show.
   */
  readonly autoFilter: AutoFilter | undefined;
  /** The column filters, by sheet column. */
  readonly filters: ReadonlyMap<number, ColumnFilter>;
  /** The table whose AutoFilter this is; none for the worksheet's. */
  readonly table?: WorkbookTable;
  /** The sheet columns whose button is hidden; their filters still apply. */
  readonly hiddenButtons?: ReadonlySet<number>;
}

/**
 * The sheet's filter scopes: the worksheet's first, when it has an
 * AutoFilter or filters, then each table that filters, in sheet order.
 * `sheetFilters` are the worksheet's filters, by default those of `sheet`.
 */
export function filterScopes(
  sheet: Pick<Sheet, "autoFilter" | "filters" | "tables">,
  sheetFilters: ReadonlyMap<number, ColumnFilter> = new Map(sheet.filters ?? []),
): FilterScope[] {
  const scopes: FilterScope[] = [];
  if (sheet.autoFilter || sheetFilters.size > 0) {
    scopes.push({ autoFilter: sheet.autoFilter, filters: sheetFilters });
  }
  for (const table of sheet.tables ?? []) {
    if (!table_filters(table)) continue;
    const filters = new Map<number, ColumnFilter>();
    for (const [index, column] of table.columns.entries()) {
      if (column.filter) filters.set(table.range.start.col + index, column.filter);
    }
    // The header row and the data rows, without the totals row.
    const { range } = table;
    const end = { row: range.end.row - (table.totalsRow ? 1 : 0), col: range.end.col };
    const hidden = tableHiddenButtons(table);
    scopes.push({
      autoFilter: { range: { ...range, end } },
      filters,
      table,
      ...(hidden.size > 0 ? { hiddenButtons: hidden } : {}),
    });
  }
  return scopes;
}

/** The scope with a filter button on cell `row`, `col`: the cell is in its AutoFilter's header row. */
export function filterScopeAt(
  sheet: Pick<Sheet, "autoFilter" | "filters" | "tables">,
  row: number,
  col: number,
): FilterScope | undefined {
  return filterScopes(sheet).find(({ autoFilter: auto_filter, hiddenButtons: hidden }) => {
    const range = auto_filter?.range;
    return (
      range?.start.row === row &&
      col >= range.start.col &&
      col <= range.end.col &&
      hidden?.has(col) !== true
    );
  });
}

/** The first index in ascending `rows` whose row is at least `row`. */
export function lowerBound(rows: Uint32Array, row: number): number {
  let low = 0;
  let high = rows.length;
  while (low < high) {
    const middle = (low + high) >>> 1;
    if (rows[middle]! < row) low = middle + 1;
    else high = middle;
  }
  return low;
}

/**
 * The rows that show: those of `survivors` (ascending, from the column
 * filters) inside the AutoFilter's body, and every row outside it, the header
 * row included. Without an AutoFilter, filters apply to every row.
 */
export function keepOutsideAutoFilter(
  survivors: Uint32Array,
  autoFilter: AutoFilter | undefined,
  rowCount: number,
): Uint32Array {
  if (!autoFilter) return survivors;

  const body = autoFilterBody(autoFilter);
  const start = Math.min(body.start, rowCount);
  const end = Math.min(body.end + 1, rowCount);
  const from = lowerBound(survivors, start);
  const to = lowerBound(survivors, end);
  const kept = new Uint32Array(start + (to - from) + Math.max(0, rowCount - end));
  for (let row = 0; row < start; row++) kept[row] = row;
  kept.set(survivors.subarray(from, to), start);
  let at = start + (to - from);
  for (let row = end; row < rowCount; row++) kept[at++] = row;
  return kept;
}

/**
 * The rows that show under several filter scopes: a row shows unless a
 * scope's filters leave it out of that scope's body. Each scope's `kept`
 * rows are ascending, as `keepOutsideAutoFilter` takes them.
 */
export function keepOutsideScopes(
  scopes: readonly { readonly kept: Uint32Array; readonly autoFilter: AutoFilter | undefined }[],
  rowCount: number,
): Uint32Array {
  const hidden = new Uint8Array(rowCount);
  for (const { kept, autoFilter: auto_filter } of scopes) {
    const body = auto_filter ? autoFilterBody(auto_filter) : { start: 0, end: rowCount - 1 };
    const end = Math.min(body.end, rowCount - 1);
    let at = lowerBound(kept, body.start);
    for (let row = body.start; row <= end; row++) {
      if (kept[at] === row) at++;
      else hidden[row] = 1;
    }
  }

  let shown = 0;
  for (let row = 0; row < rowCount; row++) if (hidden[row] === 0) shown++;
  const rows = new Uint32Array(shown);
  let at = 0;
  for (let row = 0; row < rowCount; row++) if (hidden[row] === 0) rows[at++] = row;
  return rows;
}
