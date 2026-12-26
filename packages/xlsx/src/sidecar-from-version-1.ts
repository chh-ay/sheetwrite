// Translates the hidden sheet of an XLSX file from schema version 1, which Sheetwrite wrote up to
// 0.8, into version 2. People bring their workbooks along in such files, and protected ranges or
// dashboards are only there. How cells, columns, links and rules look is in the file itself, so no
// format is translated. The format of a column's header is nowhere else and gets lost.

import type { PivotDefinition, WorkbookSnapshot } from "@sheetwrite/core";

type Fields = Record<string, unknown>;

function is_fields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** `fields` with each entry of the list `name` changed by `change`, if there is such a list. */
function with_list(fields: Fields, name: string, change: (entry: Fields) => Fields): Fields {
  const list = fields[name];
  if (!Array.isArray(list)) return fields;

  return { ...fields, [name]: list.map((entry) => (is_fields(entry) ? change(entry) : entry)) };
}

/** The number formats that make typing and dates work as the types of columns did. */
const FORMAT_OF_TYPE: ReadonlyMap<unknown, string> = new Map([
  ["text", "@"],
  ["date", "m/d/yyyy"],
]);

function column_of_version_1({
  type,
  cellStyle: style,
  headerStyle: _header,
  ...column
}: Fields): Fields {
  const number_format =
    (is_fields(style) ? style.numberFormat : undefined) ??
    column.numberFormat ??
    FORMAT_OF_TYPE.get(type);
  return number_format === undefined ? column : { ...column, numberFormat: number_format };
}

/** A link and a protected range had one `range`. */
function ranges_of_version_1({ range, style: _style, ...entry }: Fields): Fields {
  return range === undefined ? entry : { ...entry, ranges: [range] };
}

/** A filter or a sort by color holds a format. The file has the filters of its tables, too. */
function table_of_version_1(table: Fields): Fields {
  const { autoFilter: _filter, sortState: _sort, ...rest } = table;
  return JSON.stringify(table).includes('"differentialStyle"') ? rest : table;
}

/** A pivot's filter listed the `values` that it kept. An empty list showed nothing, which Excel doesn't have. */
function filter_of_version_1(filter: Fields): Fields {
  const { values, ...rest } = filter;
  if (!Array.isArray(values)) return filter;
  return values.length === 0 ? rest : { ...rest, only: values };
}

/** A dashboard's slicer with an empty selection showed nothing, too. */
function dashboard_item_of_version_1(item: Fields): Fields {
  const { selected, ...rest } = item;
  return is_empty_list(selected) ? rest : item;
}

function is_empty_list(value: unknown): boolean {
  return Array.isArray(value) && value.length === 0;
}

function list_of(fields: unknown, name: string): Fields[] {
  const list = is_fields(fields) ? fields[name] : undefined;
  return Array.isArray(list) ? list.filter(is_fields) : [];
}

function has_empty_filter(pivot: Fields): boolean {
  return list_of(pivot, "filters").some(({ values }) => is_empty_list(values));
}

/** The pivots and slicers in `sheet` that kept no item. */
function without_items(sheet: Fields): number {
  const slicers = list_of(sheet.dashboard, "items");
  return (
    list_of(sheet, "pivots").filter(has_empty_filter).length +
    slicers.filter(({ selected }) => is_empty_list(selected)).length
  );
}

/** The pivots of `snapshot` that 0.8 left out of the file itself, because `saved` has a filter without items there. */
export function pivotsLeftOutByVersion1(
  saved: unknown,
  snapshot: WorkbookSnapshot,
): Set<PivotDefinition> {
  const saved_sheets = list_of(saved, "sheets");
  return new Set(
    snapshot.sheets.flatMap((sheet) => {
      const before = saved_sheets.find(({ id }) => id === sheet.id);
      const left_out = list_of(before, "pivots").filter(has_empty_filter);
      return (sheet.pivots ?? []).filter((pivot) => left_out.some(({ id }) => id === pivot.id));
    }),
  );
}

/** The cells that 0.8 kept here differ from the file's only in how they look. */
function sheet_of_version_1({
  conditionalFormats: _rules,
  cells: _cells,
  ...sheet
}: Fields): Fields {
  const with_columns = with_list({ ...sheet, cells: [] }, "columns", column_of_version_1);
  const with_links = with_list(with_columns, "hyperlinks", ranges_of_version_1);
  const with_protection = with_list(with_links, "protectedRanges", ranges_of_version_1);
  const with_tables = with_list(with_protection, "tables", table_of_version_1);
  const with_pivots = with_list(with_tables, "pivots", (pivot) =>
    with_list(pivot, "filters", filter_of_version_1),
  );
  const { dashboard } = with_pivots;
  return is_fields(dashboard)
    ? { ...with_pivots, dashboard: with_list(dashboard, "items", dashboard_item_of_version_1) }
    : with_pivots;
}

/** The headers of the columns in `sheet` whose own format gets lost. */
function formatted_headers({ columns }: Fields): string[] {
  return (Array.isArray(columns) ? columns : []).flatMap((column) => {
    const style = is_fields(column) ? column.headerStyle : undefined;
    return is_fields(style) && Object.keys(style).length > 0 ? [String(column.header)] : [];
  });
}

/** The conditional formats in `sheet` with a number format, which 0.8 left out of the file itself. */
function rules_with_number_format({ conditionalFormats: rules }: Fields): number {
  return (Array.isArray(rules) ? rules : []).filter(
    (rule) => is_fields(rule) && is_fields(rule.style) && rule.style.numberFormat !== undefined,
  ).length;
}

/**
 * `saved` in version 2, to be checked like any other afterwards, or as it is when it isn't of
 * version 1. `on_lost` gets the name of a sheet and what gets lost there.
 */
export function sidecarFromVersion1(
  saved: unknown,
  on_lost: (sheet: string, message: string) => void,
): unknown {
  if (!is_fields(saved) || saved.schemaVersion !== 1) return saved;

  const translate = (sheet: Fields): Fields => {
    const headers = formatted_headers(sheet);
    if (headers.length > 0) {
      const names = headers.join(", ");
      on_lost(
        String(sheet.name),
        `The format of these column headers, saved by Sheetwrite 0.8, was dropped: ${names}`,
      );
    }
    const rules = rules_with_number_format(sheet);
    if (rules > 0) {
      on_lost(
        String(sheet.name),
        `Conditional formats with a number format, saved by Sheetwrite 0.8, lost it: ${rules}`,
      );
    }
    const empty = without_items(sheet);
    if (empty > 0) {
      on_lost(
        String(sheet.name),
        `PivotTables and slicers whose filter kept no item, saved by Sheetwrite 0.8, show all items now: ${empty}`,
      );
    }
    return sheet_of_version_1(sheet);
  };
  return { ...with_list(saved, "sheets", translate), schemaVersion: 2 };
}
