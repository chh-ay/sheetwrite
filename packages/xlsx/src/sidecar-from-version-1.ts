// Translates the hidden sheet of an XLSX file from schema version 1, which Sheetwrite wrote up to
// 0.8, into version 2. People bring their workbooks along in such files, and protected ranges or
// dashboards are only there. How cells, columns, links and rules look is in the file itself, so no
// format is translated. The format of a column's header is nowhere else and gets lost.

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

/** The cells that 0.8 kept here differ from the file's only in how they look. */
function sheet_of_version_1({
  conditionalFormats: _rules,
  cells: _cells,
  ...sheet
}: Fields): Fields {
  const with_columns = with_list({ ...sheet, cells: [] }, "columns", column_of_version_1);
  const with_links = with_list(with_columns, "hyperlinks", ranges_of_version_1);
  const with_protection = with_list(with_links, "protectedRanges", ranges_of_version_1);
  return with_list(with_protection, "tables", table_of_version_1);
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
    return sheet_of_version_1(sheet);
  };
  return { ...with_list(saved, "sheets", translate), schemaVersion: 2 };
}
