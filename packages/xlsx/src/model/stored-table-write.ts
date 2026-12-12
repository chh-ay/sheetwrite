/*
 * Writes back the tables only Excel's data model holds (stored tables) when
 * the export writes Sheetwrite's model instead of keeping Excel's part: each
 * one becomes a model table its Power Query query loads, as Excel loads a
 * query "Only Create Connection" and "Add to Data Model", with the rows Excel
 * stored, in their stored order.
 *
 * Excel's model reads the query binding of each table from the kept part: the
 * table's partition names its data source, whose encrypted connection string
 * names the query (`Location=`). A table bound to another provider, or whose
 * binding cannot be read, cannot be loaded the same way, and is not written.
 *
 * A stored column's data identifiers are written as Excel stored them, with
 * its dictionary; a value-encoded column (`arithmetic`) gets a dictionary of
 * the values its rows use, in value order.
 */

import type {
  DecodedStoredColumn,
  DecodedStoredTable,
  StoredTable,
  WorkbookSnapshot,
} from "@sheetwrite/core";

import { retainedPartBytes } from "../preservation.js";
import { MASHUP_PROVIDER } from "../query-connection.js";
import { queriesDigest } from "../query-digest.js";
import type { XlsxCodecContext } from "../resources.js";
import { readBackupFiles } from "./backup-read.js";
import { FIRST_DATA_ID, idEncoded } from "./column-store.js";
import { cryptKeyBytes, decryptDataSourceText } from "./data-source-cipher.js";
import type { ModelColumn, ModelColumnType } from "./item-data.js";
import { decodeStoredTables, isUnreadableStore } from "./stored-table-read.js";

/** The Power Query query that loads a stored table, and the connection Excel names after it. */
export interface StoredQueryBinding {
  /** The query's name in the workbook's mashup (`Location=`). */
  readonly query: string;
  /** The workbook connection that loads the table, such as `Query - Sales`. */
  readonly connection: string;
}

const TEXT = new TextDecoder("utf-8");
/**
 * A value-encoded column whose identifiers span at most this many per row
 * (plus `DENSE_SPAN_MIN`) is renumbered through a table over the span: 4
 * bytes per identifier, so at most twice the column's own identifiers.
 */
const DENSE_SPAN_PER_ROW = 2;
const DENSE_SPAN_MIN = 1024;

const MODEL_TYPES: Readonly<Record<StoredTable["columns"][number]["type"], ModelColumnType>> = {
  text: "text",
  whole: "wholeNumber",
  decimal: "decimalNumber",
  currency: "decimalNumber",
  date: "date",
  boolean: "boolean",
};

function unescape_xml(value: string): string {
  return value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&amp;", "&");
}

function element_text(xml: string, name: string): string | undefined {
  const found = new RegExp(`<${name}\\b[^>]*>([^<]*)</${name}>`, "u").exec(xml)?.[1];
  return found === undefined ? undefined : unescape_xml(found);
}

/**
 * The `Location=` of a Power Query connection string, the query it runs, or
 * undefined for another provider. OLE DB quotes a value that holds `;` or
 * quotes, doubling its quotes.
 */
export function mashupLocation(connection: string): string | undefined {
  if (!connection.startsWith(MASHUP_PROVIDER)) return undefined;
  const rest = connection.slice(MASHUP_PROVIDER.length);
  if (rest.startsWith('"')) {
    let value = "";
    for (let index = 1; index < rest.length; index += 1) {
      const character = rest.charAt(index);
      if (character !== '"') value += character;
      else if (rest.charAt(index + 1) === '"') {
        value += '"';
        index += 1;
      } else return value;
    }
    return undefined;
  }
  const end = rest.indexOf(";");
  return end < 0 ? rest : rest.slice(0, end);
}

/**
 * The query binding of each of Excel's model tables `tables` (by Excel's
 * table ID) in the kept model part, or why it has none it can be loaded by.
 */
export function storedQueryBindings(
  part: Uint8Array,
  tables: readonly string[],
  maxBytes: number,
): Map<string, StoredQueryBinding | string> {
  const paths: string[] = [];
  const contents =
    readBackupFiles(
      part,
      (path) => {
        const wanted =
          path.endsWith("CryptKey.bin") || path.endsWith(".ds.xml") || path.endsWith(".prt.xml");
        if (wanted) paths.push(path);
        return wanted;
      },
      maxBytes,
    ) ?? [];
  let key: Uint8Array | undefined;
  const sources = new Map<string, string>();
  const partitions = new Map<string, string>();
  for (const [index, path] of paths.entries()) {
    const bytes = contents[index];
    if (bytes === undefined) continue;
    if (path.endsWith("CryptKey.bin")) {
      key = cryptKeyBytes(bytes);
      continue;
    }
    const xml = TEXT.decode(bytes);
    const id = element_text(xml, "ID");
    if (path.endsWith(".ds.xml")) {
      if (id !== undefined) sources.set(id, xml);
      continue;
    }
    // A partition sits in its measure group's folder, `<table>.<version>.det`.
    const folder = path.split("\\").find((segment) => /\.\d+\.det$/u.test(segment));
    const data_source = element_text(xml, "DataSourceID");
    if (folder !== undefined && data_source !== undefined) {
      partitions.set(folder.replace(/\.\d+\.det$/u, ""), data_source);
    }
  }
  const bindings = new Map<string, StoredQueryBinding | string>();
  for (const table of tables) {
    const source = sources.get(partitions.get(table) ?? "");
    const name = source && element_text(source, "Name");
    const encrypted = source && element_text(source, "ConnectionString");
    if (name === undefined || encrypted === undefined) {
      bindings.set(table, "its data source cannot be read");
      continue;
    }
    const connection = key && decryptDataSourceText(encrypted, key);
    if (connection === undefined) {
      bindings.set(table, "its connection cannot be decrypted");
      continue;
    }
    const query = mashupLocation(connection);
    bindings.set(
      table,
      query === undefined
        ? "it is loaded by a source other than Power Query"
        : { query, connection: name },
    );
  }
  return bindings;
}

/** The values of a column's dictionary, in identifier order, as the model types them. */
function dictionary(
  column: DecodedStoredColumn,
  type: ModelColumnType,
): (string | number | boolean)[] {
  const { values } = column;
  if (values.encoding === "text") {
    const strings: string[] = [];
    let start = 0;
    for (const end of values.ends) {
      strings.push(values.text.slice(start, end));
      start = end;
    }
    return strings;
  }
  if (values.encoding !== "numbers") return [];
  const numbers = Array.from(values.numbers);
  return type === "boolean" ? numbers.map((value) => value !== 0) : numbers;
}

/**
 * A value-encoded column (each identifier stands for `(id + base) /
 * magnitude`) as one of hash identifiers: the identifiers its rows use, in
 * order, become `FIRST_DATA_ID`, `FIRST_DATA_ID + 1`, …, so the dictionary is
 * in value order.
 */
function value_encoded(
  column: DecodedStoredColumn,
  base: number,
  magnitude: number,
  type: ModelColumnType,
): { rowIds: Int32Array; values: (number | boolean)[] } {
  const source = column.ids;
  const rows = source.length;
  let lowest = Number.POSITIVE_INFINITY;
  let highest = Number.NEGATIVE_INFINITY;
  for (let row = 0; row < rows; row += 1) {
    const id = source[row] ?? 0;
    if (id < FIRST_DATA_ID) continue;
    if (id < lowest) lowest = id;
    if (id > highest) highest = id;
  }
  const row_ids = new Int32Array(rows);
  let ids: Int32Array;
  if (highest - lowest <= DENSE_SPAN_PER_ROW * rows + DENSE_SPAN_MIN) {
    // Identifiers close together: number them through a table over their span, in one pass.
    const span = Number.isFinite(lowest) ? highest - lowest + 1 : 0;
    const renumbered = new Int32Array(span);
    for (let row = 0; row < rows; row += 1) {
      const id = source[row] ?? 0;
      if (id >= FIRST_DATA_ID) renumbered[id - lowest] = 1;
    }
    const used: number[] = [];
    for (let offset = 0; offset < span; offset += 1) {
      if (renumbered[offset] === 0) continue;
      renumbered[offset] = FIRST_DATA_ID + used.length;
      used.push(lowest + offset);
    }
    for (let row = 0; row < rows; row += 1) {
      const id = source[row] ?? 0;
      row_ids[row] = id < FIRST_DATA_ID ? id : (renumbered[id - lowest] ?? 0);
    }
    ids = Int32Array.from(used);
  } else {
    // Identifiers far apart: sort the distinct ones and find each row's by binary search.
    const sorted = Int32Array.from(source).sort();
    let count = 0;
    for (const id of sorted) {
      if (id >= FIRST_DATA_ID && (count === 0 || sorted[count - 1] !== id)) sorted[count++] = id;
    }
    ids = sorted.subarray(0, count);
    for (let row = 0; row < rows; row += 1) {
      const id = source[row] ?? 0;
      if (id < FIRST_DATA_ID) {
        row_ids[row] = id;
        continue;
      }
      let low = 0;
      let high = count - 1;
      while (low < high) {
        const middle = (low + high) >>> 1;
        if ((ids[middle] ?? 0) < id) low = middle + 1;
        else high = middle;
      }
      row_ids[row] = FIRST_DATA_ID + low;
    }
  }
  const values = Array.from(ids, (id): number | boolean => {
    const value = (id + base) / magnitude;
    return type === "boolean" ? value !== 0 : value;
  });
  return { rowIds: row_ids, values };
}

/** A stored table the export can write back: its columns as Excel stored them, and its query. */
export interface StoredWrite {
  readonly columns: readonly ModelColumn[];
  readonly binding: StoredQueryBinding;
}

/** Each stored table's columns and query, by stored table ID, or why it cannot be written. */
export type StoredWrites = ReadonlyMap<string, StoredWrite | string>;

/**
 * Whether the mashup that defines `query` is written: the retained Power
 * Query part while the saved queries are as imported, or else the saved
 * query of that name, which a Power Query codec writes anew.
 */
function query_written(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
  query: string,
): boolean {
  const source = snapshot.workbook.xlsxSource;
  const digest = queriesDigest(snapshot.workbook.queries);
  if (
    source?.graphs.some((graph) => graph.queries === digest && graph.type.endsWith("/customXml"))
  ) {
    return true;
  }
  return (
    context.options?.powerQuery !== undefined &&
    (snapshot.workbook.queries ?? []).some((saved) => saved.name === query)
  );
}

/**
 * The stored tables of `snapshot` as the export writes them back, read from
 * the kept model part: their rows, and the query each is loaded by. A step
 * per table, so a long read leaves the page responsive in between.
 */
export async function readStoredWrites(
  snapshot: WorkbookSnapshot,
  context: XlsxCodecContext,
): Promise<StoredWrites> {
  const tables = snapshot.workbook.dataModel?.storedTables ?? [];
  const writes = new Map<string, StoredWrite | string>();
  const source = snapshot.workbook.xlsxSource;
  const target = source?.graphs.find((graph) => graph.dataModel !== undefined)?.target;
  const part = source && target !== undefined ? retainedPartBytes(source, target) : undefined;
  if (part === undefined) {
    for (const table of tables) writes.set(table.id, "the workbook no longer holds its rows");
    return writes;
  }
  const max_bytes = context.limits.maxEntryUncompressedBytes;
  const bindings = storedQueryBindings(
    part,
    tables.map((table) => table.source.table),
    max_bytes,
  );
  for (const table of tables) {
    const binding = bindings.get(table.source.table) ?? "it has no data source";
    if (typeof binding === "string") {
      writes.set(table.id, binding);
      continue;
    }
    if (!query_written(snapshot, context, binding.query)) {
      writes.set(table.id, `its query ${binding.query} is no longer in the workbook`);
      continue;
    }
    // Each table's read is a task of its own, so the page paints and takes input in between.
    const { promise: next_task, resolve } = Promise.withResolvers<void>();
    setTimeout(resolve, 0);
    await next_task;
    try {
      const [decoded] = decodeStoredTables(part, [table], max_bytes);
      if (decoded === undefined) throw new Error("no rows");
      writes.set(table.id, { columns: storedModelColumns(table, decoded), binding });
    } catch (error) {
      if (!isUnreadableStore(error)) throw error;
      writes.set(table.id, `its rows cannot be read (${error.message})`);
    }
  }
  return writes;
}

/** The columns of a stored table, from its decoded rows, each with its stored identifiers. */
export function storedModelColumns(table: StoredTable, decoded: DecodedStoredTable): ModelColumn[] {
  const by_id = new Map(decoded.columns.map((column) => [column.id, column]));
  return table.columns.flatMap((column): ModelColumn[] => {
    const rows = by_id.get(column.id);
    if (rows === undefined) return [];
    const type = MODEL_TYPES[column.type];
    const { values } = rows;
    const encoded =
      values.encoding === "arithmetic"
        ? value_encoded(rows, values.base, values.magnitude, type)
        : { rowIds: rows.ids, values: dictionary(rows, type) };
    return [
      {
        name: column.name,
        id: column.id,
        type,
        encoded: idEncoded(encoded.rowIds, encoded.values),
      },
    ];
  });
}
