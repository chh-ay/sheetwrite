// The AutoFilter's header dropdown, loaded on first use: what it lists and
// does. The commands of Data › Filter are in `autofilter-commands.ts`.

import { colToA1 } from "./a1.js";
import { AutoFilterMenu, type AutoFilterMenuRequest } from "./autofilter-menu.js";
import { parseTypedNumber } from "./cell-input.js";
import { cellLook } from "./cell-look.js";
import { formatNumber } from "./number-texts.js";
import { autoFilterBody, type FilterScope, filterScopeAt, lowerBound } from "./store/autofilter.js";
import type { StoreDataEngine } from "./store/data-engine.js";
import { storeEngine } from "./store/engine-registry.js";
import type { CellScalar, Column, ColumnFilter } from "./types/cell.js";
import type { Sheet } from "./types/document.js";
import type { Grid, IconOverrides } from "./types/grid.js";
import type { Theme } from "./types/render.js";

/** What the dropdown needs from the grid beyond its public methods. */
export interface AutoFilterHost {
  readonly grid: Grid;
  /** The grid's element: the dropdown's parent, and where focus returns. */
  readonly host: HTMLElement;
  readonly theme: Theme;
  /** The host's glyph overrides (`config.icons`). */
  readonly icons: () => IconOverrides | undefined;
  readonly sheet: () => Sheet;
  /** Sheet row `row`, column `col` in client coordinates, or `null` when it is not in view. */
  readonly anchor: (
    row: number,
    col: number,
  ) => { readonly left: number; readonly top: number; readonly bottom: number } | null;
  /** Run `dispose` when the grid is destroyed. */
  readonly adopt: (dispose: () => void) => void;
  /** Tell the user `message` in an alert dialog, as when Excel refuses a sort. */
  readonly alert: (title: string, message: string) => void;
  /** Set or clear `col`'s filter in the table `tableId`, else in the worksheet AutoFilter. */
  readonly setColumnFilter: (
    tableId: string | undefined,
    col: number,
    filter: ColumnFilter | null,
  ) => void;
}

/** Most values a dropdown lists, as Excel's list shows at most 10,000. */
const AUTO_FILTER_VALUE_LIMIT = 10_000;

/** Date codes: a year, a day or month next to a separator, or a month name. */
const DATE_FORMAT = /y{2}|d{1,2}[/.-]|[/.-]d{1,2}|m{3}/i;

/** Each grid's dropdown, built on its first open. */
const menus = new WeakMap<AutoFilterHost, AutoFilterMenu>();

/** The grid's one filter dropdown, which AutoFilter and pivot header buttons share. */
export function filterMenuOf(host: AutoFilterHost): AutoFilterMenu {
  const menu = menus.get(host);
  if (menu) return menu;
  const built = new AutoFilterMenu(host.host, host.theme, host.icons);
  menus.set(host, built);
  host.adopt(() => {
    built.destroy();
    menus.delete(host);
  });
  return built;
}

/** Open the dropdown of the header cell at sheet `row`, `col`, as its button or Alt+Down does. */
export function openAutoFilterMenu(host: AutoFilterHost, row: number, col: number): void {
  const request = auto_filter_request(host, row, col);
  if (request) filterMenuOf(host).open(request);
}

/**
 * Whether a column's dropdown offers Number, Text or Date Filters. As recorded
 * in Excel, the kind of most listed values wins, and of equally many text goes
 * before numbers and numbers before dates. A number that `formats` shows as a
 * date is a date. Truth values alone are numbers. A column with no values goes
 * by its format.
 */
export function filterColumnKind(
  column: Column | undefined,
  values: readonly CellScalar[],
  formats: readonly (string | undefined)[],
): "number" | "text" | "date" {
  let dates = 0;
  let numbers = 0;
  let texts = 0;
  let truth_values = 0;
  for (const [index, value] of values.entries()) {
    if (typeof value === "number") {
      if (DATE_FORMAT.test(formats[index] ?? "")) dates++;
      else numbers++;
    } else if (typeof value === "boolean") {
      truth_values++;
    } else if (value !== null && value !== "") {
      texts++;
    }
  }
  if (dates + texts === 0) {
    if (numbers + truth_values > 0) return "number";
    return DATE_FORMAT.test(cellLook(column).numberFormat ?? "") ? "date" : "text";
  }
  texts += truth_values;
  if (texts >= numbers && texts >= dates) return "text";
  return numbers >= dates ? "number" : "date";
}

/**
 * What the dropdown of the header cell at sheet `row`, `col` shows and does;
 * `null` without an AutoFilter, the worksheet's or a table's, there.
 */
function auto_filter_request(
  host: AutoFilterHost,
  row: number,
  col: number,
): AutoFilterMenuRequest | null {
  const { grid } = host;
  const sheet = host.sheet();
  const scope = filterScopeAt(sheet, row, col);
  const range = scope?.autoFilter?.range;
  const engine = storeEngine(grid.store);
  if (!scope || !range || !engine) return null;
  const anchor = host.anchor(range.start.row, col);
  if (!anchor) return null;

  const column = sheet.columns[col];
  const { values, formats, counts, kept, rows, total } = autoFilterValues(
    engine,
    sheet,
    scope,
    col,
    AUTO_FILTER_VALUE_LIMIT,
  );
  const kind = filterColumnKind(column, values, formats);
  // Each listed value shows as its first cell shows it. Typed condition values
  // take the format of the first listed date, else the column's.
  const format_of = new Map<CellScalar, string | undefined>();
  for (const [index, value] of values.entries()) format_of.set(value, formats[index]);
  const typed_format =
    (kind === "date" ? formats.find((code) => DATE_FORMAT.test(code ?? "")) : undefined) ??
    cellLook(column).numberFormat;
  const shown_format = (value: number): string | undefined =>
    format_of.has(value) ? format_of.get(value) : typed_format;
  const format = (value: CellScalar): string =>
    typeof value === "number"
      ? formatNumber(value, shown_format(value), column?.numberLocale)
      : typeof value === "boolean"
        ? value
          ? "TRUE"
          : "FALSE"
        : (value ?? "");
  const header_value = grid.store.getCell({ sheet: sheet.id, row: range.start.row, col }).resolved;
  return {
    anchor,
    header:
      header_value === null || header_value === ""
        ? `Column ${colToA1(col)}`
        : format(header_value),
    kind,
    // As in Excel, only numbers that show as dates group by year, month and day.
    isDate: (value) => DATE_FORMAT.test(format_of.get(value) ?? ""),
    values,
    counts,
    kept,
    rows,
    total,
    filter: scope.filters.get(col),
    format,
    parse: (text) => parseTypedNumber(text) ?? text,
    // The header cell is selected, so this is off only while the grid is read-only.
    canSort: !grid.getCommandState("sortAsc").disabled,
    sort: (ascending) => {
      // As in Excel, a table sorts its data rows, never its totals row.
      const current = filterScopeAt(host.sheet(), row, col)?.autoFilter?.range;
      if (!current) return;
      const result = grid.sortRange(current, [{ col, ascending }], { hasHeader: true });
      if (result.status === "rejected") host.alert("Sort", result.issues[0]?.message ?? "");
    },
    apply: (filter) => host.setColumnFilter(scope.table?.id, col, filter),
    closed: () => host.host.focus({ preventScroll: true }),
  };
}

/**
 * What the dropdown of `col` lists: the distinct values of the rows below
 * the header of `scope`'s AutoFilter that its other columns' filters keep,
 * as Excel lists them, with the number format of each one's first cell and
 * how many of those rows hold it; of those values, the ones the column's own
 * filter keeps (`null` when it has none, so every listed value is kept); how
 * many rows the other filters keep; and how many rows the list has below its
 * header.
 */
export function autoFilterValues(
  engine: StoreDataEngine,
  sheet: Sheet,
  scope: FilterScope,
  col: number,
  limit: number,
): {
  values: CellScalar[];
  formats: (string | undefined)[];
  counts: Uint32Array;
  kept: CellScalar[] | null;
  rows: number;
  total: number;
} {
  if (!scope.autoFilter) {
    return { values: [], formats: [], counts: new Uint32Array(), kept: null, rows: 0, total: 0 };
  }
  const body = autoFilterBody(scope.autoFilter);
  const total = body.end - body.start + 1;
  const filters = new Map(scope.filters);
  const own = filters.get(col);
  filters.delete(col);
  const only = filters.size > 0 ? engine.filteredRows(sheet.id, filters) : undefined;
  // `only` is ascending, so the rows of the list are one slice of it.
  const rows = only ? lowerBound(only, body.end + 1) - lowerBound(only, body.start) : total;
  const { values, formats, counts } = engine.distinctEntries(
    sheet.id,
    col,
    limit,
    { start: body.start, end: body.end + 1 },
    only,
  );
  if (!own) return { values, formats, counts, kept: null, rows, total };

  // A value list keeps the listed values it names, which needs no second scan.
  if (own.kind === "values") {
    const named = new Set(own.values);
    const kept = values.filter((value) => named.has(value));
    return { values, formats, counts, kept, rows, total };
  }
  // Any other filter: the values of the rows every filter keeps, its own included.
  filters.set(col, own);
  const kept = engine.distinctValues(
    sheet.id,
    col,
    limit,
    { start: body.start, end: body.end + 1 },
    engine.filteredRows(sheet.id, filters),
  );
  return { values, formats, counts, kept, rows, total };
}
