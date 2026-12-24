// The hidden sheet that Sheetwrite 0.8 and older wrote into XLSX files, in today's form: people
// bring their workbooks along in such files, and protected ranges or dashboards are only there.
// How cells, columns, links and rules look is in the file itself, so no old format is read.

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

function column_of_old({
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
function ranges_of_old({ range, style: _style, ...entry }: Fields): Fields {
  return range === undefined ? entry : { ...entry, ranges: [range] };
}

/** A filter or a sort by color holds a format. The file has the filters of its tables, too. */
function table_of_old(table: Fields): Fields {
  const { autoFilter: _filter, sortState: _sort, ...rest } = table;
  return JSON.stringify(table).includes('"differentialStyle"') ? rest : table;
}

function sheet_of_old({ conditionalFormats: _rules, ...sheet }: Fields): Fields {
  const with_columns = with_list(sheet, "columns", column_of_old);
  const with_links = with_list(with_columns, "hyperlinks", ranges_of_old);
  const with_protection = with_list(with_links, "protectedRanges", ranges_of_old);
  return with_list(with_protection, "tables", table_of_old);
}

/** `saved` as today's version would have written it, to be checked like any other afterwards. */
export function sidecarOfToday(saved: unknown): unknown {
  if (!is_fields(saved) || saved.schemaVersion !== 1) return saved;
  return { ...with_list(saved, "sheets", sheet_of_old), schemaVersion: 2 };
}
