/*
 * The rows of the model tables that only Excel's data model holds, read
 * from the column store in `xl/model/item.data` ([MS-XLDM] 2.3, 2.7).
 *
 * Each model table has a table store (`<table>.<version>.tbl.xml`): per column, its
 * dictionary (a hash dictionary file, or a value encoding with `BaseId` and
 * `Magnitude`), its column data file and, per segment, the bit width, `Min`
 * and the used size of the XMHybridRLE primary segment. Excel cuts a segment
 * every 1,048,576 rows and reorders rows within them for compression, so the
 * rows come in Excel's storage order. A text dictionary holds pages that are
 * plain UTF-16 or Huffman-coded ([MS-XLDM] 2.3.2.1.2.4.2, 2.7.4).
 *
 * The hash indexes and hierarchy files of a column are most of the part and
 * no read needs them, so only the table stores, dictionaries and column data
 * files are unpacked.
 */

import type {
  DecodedStoredColumn,
  DecodedStoredTable,
  StoredColumnType,
  StoredColumnValues,
  StoredTable,
  StoredTableColumn,
} from "@sheetwrite/core";

import { readBackupFiles } from "./backup-read.js";

/** Prefix of a stored table's ID before Excel's ID of the model table. */
const STORED_TABLE_PREFIX = "excel-model:";

const TEXT = new TextDecoder("utf-8");
const UTF16 = new TextDecoder("utf-16le");
/** 2.3.2.1.3.1 XM_TYPE of a dictionary. */
const XM_TYPE_REAL = 1;
const XM_TYPE_STRING = 2;
/** 2.3.3.1.1: a hash dictionary starts with its type and five hash elements (28 bytes). */
const DICTIONARY_HEADER_BYTES = 28;
/** 2.3.2.1.2.4: the marks around each page of strings. */
const STRING_STORE_BEGIN = 0xaabbccdd | 0;
const STRING_STORE_END = 0xabcdabcd | 0;
/** 2.3.2.1.2.4.2: a compressed page of one character set; any other is of several. */
const SINGLE_CHARACTER_SET = 0xaba91;
/** 2.7.4: the code lengths of the 256 byte symbols, two to a byte. */
const CODE_LENGTH_BYTES = 128;
/**
 * The value of the first primary segment entry that takes its rows from the bit-packed
 * subsegment. A later one has this less the number of packed rows before it.
 */
const FROM_SUBSEGMENT = -1;
const BITS_PER_WORD = 64;
const ROW_NUMBER_COLUMN = "__XL_RowNumber";
/** The `Settings` bit of a calculated column in a table store (3073, against 1025 for another). */
const CALCULATED = 2048;

/** DBType ([MS-XLDM] 2.5.2.21) of each column type Sheetwrite reads. */
const COLUMN_TYPES: Readonly<Record<number, StoredColumnType>> = {
  2: "whole",
  3: "whole",
  4: "decimal",
  5: "decimal",
  6: "currency",
  7: "date",
  11: "boolean",
  20: "whole",
  130: "text",
};

class UnreadableStore extends Error {}

function check(condition: boolean, what: string): asserts condition {
  if (!condition) throw new UnreadableStore(what);
}

/** One segment of a column data file, as the table store describes it. */
interface Segment {
  rows: number;
  width: number;
  min: number;
  /** 4-byte words of (value, count) pairs used in the primary segment. */
  primaryWords: number;
}

/** One column as the table store describes it. */
interface ColumnStore {
  name: string;
  type: StoredColumnType;
  dictionaryFile: string | undefined;
  /** Excel's value encoding, when the column has no dictionary file. */
  encoding: { base: number; magnitude: number } | undefined;
  dataFile: string;
  segments: Segment[];
}

const unescape = (value: string) =>
  value
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&quot;", '"')
    .replaceAll("&amp;", "&");

const property = (xml: string, name: string) =>
  new RegExp(`<${name}\\b[^>]*>([^<]*)</${name}>`, "u").exec(xml)?.[1];

/** The top-level `XMRawColumn` objects of a table store, each one's whole XML. */
function raw_columns(xml: string): string[] {
  const opener = '<XMObject class="XMRawColumn"';
  const found: string[] = [];
  const tag = /<(\/?)XMObject\b(?:"[^"]*"|[^>"])*?(\/?)>/gu;
  let start = xml.indexOf(opener);
  while (start >= 0) {
    tag.lastIndex = start;
    let depth = 0;
    let end = -1;
    for (let match = tag.exec(xml); match !== null; match = tag.exec(xml)) {
      if (match[2] === "/") continue;
      depth += match[1] === "/" ? -1 : 1;
      if (depth === 0) {
        end = tag.lastIndex;
        break;
      }
    }
    check(end > start, "a column of the table store is not closed");
    found.push(xml.slice(start, end));
    start = xml.indexOf(opener, end);
  }
  return found;
}

/** The segments of one column: each top-level segment, its compression and rows. */
function column_segments(column: string, data_objects: number): Segment[] {
  const segments_xml = column.slice(column.indexOf("<Name>Segments</Name>"), data_objects);
  const rows = [
    ...segments_xml.matchAll(
      /<XMObject class="XMColumnSegment"[^>]*><Properties><Records[^>]*>(\d+)</gu,
    ),
  ]
    // Each segment holds one subsegment of the same rows, listed after it.
    .filter((_match, index) => index % 2 === 0)
    .map((match) => Number(match[1]));
  const compressions = [
    ...segments_xml.matchAll(
      /class="XMHybridRLECompressionInfo&lt;class XMRENoSplitCompressionInfo&lt;(\d+)>>"[\s\S]*?<StorageUsedSize[^>]*>(\d+)<[\s\S]*?<Min[^>]*>(-?\d+)</gu,
    ),
  ];
  check(rows.length === compressions.length, "a segment has no bit-packing compression");
  return compressions.map((match, index) => ({
    rows: rows[index] ?? 0,
    width: Number(match[1]),
    primaryWords: Number(match[2]),
    min: Number(match[3]),
  }));
}

/** Every column but the row number of a table store, as it describes them. */
function column_stores(xml: string): ColumnStore[] {
  return raw_columns(xml).flatMap((column): ColumnStore[] => {
    const name = unescape(/name="([^"]*)"/u.exec(column)?.[1] ?? "");
    // A calculated column's rows are the model's to compute, and import reads its formula.
    if (name === ROW_NUMBER_COLUMN || (Number(property(column, "Settings")) & CALCULATED) !== 0) {
      return [];
    }
    // The intrinsic hierarchy of a value-encoded column has data objects of its own; the column's come last.
    const data_objects = column.lastIndexOf("<DataObjects>");
    check(data_objects >= 0, `column ${name} has no data objects`);
    const own = column.slice(data_objects);
    const dictionary_class = unescape(/class="(XM\w*DataDictionary[^"]*)"/u.exec(own)?.[1] ?? "");
    const data_file = /name="([^"]*\.idf)"/u.exec(own)?.[1];
    check(data_file !== undefined, `column ${name} has no column data file`);
    const value_encoded = dictionary_class.startsWith("XMValueDataDictionary");
    const magnitude = Number(property(own, "Magnitude"));
    const base = Number(property(own, "BaseId"));
    check(
      !value_encoded || (Number.isFinite(base) && Number.isFinite(magnitude) && magnitude !== 0),
      `column ${name} has no value encoding`,
    );
    return [
      {
        name,
        type: COLUMN_TYPES[Number(property(column, "DBType"))] ?? "decimal",
        dictionaryFile: value_encoded ? undefined : /name="([^"]*\.dictionary)"/u.exec(own)?.[1],
        encoding: value_encoded ? { base, magnitude } : undefined,
        dataFile: unescape(data_file),
        segments: column_segments(column, data_objects),
      },
    ];
  });
}

/** Reads little-endian values from a file, failing past its end. */
class Reader {
  private readonly view: DataView;
  at = 0;
  constructor(readonly bytes: Uint8Array) {
    this.view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }
  private take(size: number): number {
    check(this.at + size <= this.bytes.length, "a file ends early");
    const at = this.at;
    this.at += size;
    return at;
  }
  u8(): number {
    return this.view.getUint8(this.take(1));
  }
  i32(): number {
    return this.view.getInt32(this.take(4), true);
  }
  u32(): number {
    return this.view.getUint32(this.take(4), true);
  }
  i64(): number {
    return Number(this.view.getBigInt64(this.take(8), true));
  }
  f64(): number {
    return this.view.getFloat64(this.take(8), true);
  }
  skip(size: number): void {
    this.take(size);
  }
  slice(size: number): Uint8Array {
    const at = this.take(size);
    return this.bytes.subarray(at, at + size);
  }
}

/** A Huffman-coded page of strings and the bit offset where each of its strings starts. */
interface HuffmanPage {
  totalBits: number;
  /** The high byte of every character of a single-character-set page, or -1. */
  characterSet: number;
  lengths: Uint8Array;
  bits: Uint8Array;
  starts: number[];
}

/** Canonical Huffman codes (2.7.4): symbol by `length << 16 | code`. */
function huffman_codes(lengths: Uint8Array): Map<number, number> {
  const symbols = [...lengths.keys()]
    .filter((symbol) => (lengths[symbol] ?? 0) > 0)
    .sort((left, right) => (lengths[left] ?? 0) - (lengths[right] ?? 0) || left - right);
  const codes = new Map<number, number>();
  let code = 0;
  let length = lengths[symbols[0] ?? 0] ?? 0;
  for (const symbol of symbols) {
    const symbol_length = lengths[symbol] ?? 0;
    code <<= symbol_length - length;
    length = symbol_length;
    codes.set((length << 16) | code, symbol);
    code += 1;
  }
  return codes;
}

/** The strings of a Huffman page, in the order of their start offsets. */
function huffman_strings(page: HuffmanPage): Map<number, string> {
  const codes = huffman_codes(page.lengths);
  const starts = [...page.starts].sort((left, right) => left - right);
  const strings = new Map<number, string>();
  starts.forEach((start, index) => {
    const end = starts[index + 1] ?? page.totalBits;
    const units: number[] = [];
    let code = 0;
    let length = 0;
    for (let position = start; position < end; position += 1) {
      // The bit stream is stored with each pair of bytes swapped.
      const byte = page.bits[(position >> 3) ^ 1] ?? 0;
      code = (code << 1) | ((byte >> (7 - (position & 7))) & 1);
      length += 1;
      const symbol = codes.get((length << 16) | code);
      if (symbol === undefined) {
        check(length < 16, "a Huffman code is longer than 15 bits");
        continue;
      }
      units.push(symbol);
      code = 0;
      length = 0;
    }
    const characters: number[] = [];
    if (page.characterSet >= 0) {
      for (const unit of units) characters.push(unit | (page.characterSet << 8));
    } else {
      for (let index_in = 0; index_in + 1 < units.length; index_in += 2) {
        characters.push((units[index_in] ?? 0) | ((units[index_in + 1] ?? 0) << 8));
      }
    }
    let text = "";
    for (let chunk = 0; chunk < characters.length; chunk += 4096) {
      text += String.fromCharCode(...characters.slice(chunk, chunk + 4096));
    }
    strings.set(start, text);
  });
  return strings;
}

/** A text dictionary (2.3.2.1.2): its strings in identifier order, joined, with their ends. */
function text_dictionary(reader: Reader): StoredColumnValues {
  reader.i64();
  reader.u8();
  reader.i64();
  const page_count = reader.i64();
  const pages: (string[] | HuffmanPage)[] = [];
  for (let page = 0; page < page_count; page += 1) {
    reader.i64();
    reader.u8();
    reader.i64();
    reader.i64();
    const compressed = reader.u8();
    check(reader.i32() === STRING_STORE_BEGIN, "a string page has no begin mark");
    if (compressed === 0) {
      reader.i64();
      const used = reader.i64();
      const allocation = reader.i64();
      check(used * 2 <= allocation, "a string page uses more than it allocates");
      const text = UTF16.decode(reader.slice(allocation).subarray(0, used * 2));
      pages.push(text.split("\u0000").slice(0, -1));
    } else {
      const total_bits = reader.u32();
      const single = reader.u32() === SINGLE_CHARACTER_SET;
      const allocation = reader.i64();
      const character_set = single ? reader.u8() : -1;
      reader.u32();
      const packed = reader.slice(CODE_LENGTH_BYTES);
      const lengths = new Uint8Array(256);
      packed.forEach((pair, index) => {
        lengths[2 * index] = pair & 0xf;
        lengths[2 * index + 1] = pair >> 4;
      });
      reader.i64();
      pages.push({
        totalBits: total_bits,
        characterSet: character_set,
        lengths,
        bits: reader.slice(allocation),
        starts: [],
      });
    }
    check(reader.i32() === STRING_STORE_END, "a string page has no end mark");
  }
  // 2.3.2.1.2.5: one record handle per string, in identifier order: its offset and page.
  const handles = reader.i64();
  check(reader.i32() === 8, "a record handle is not 8 bytes");
  const records: [offset: number, page: number][] = [];
  for (let index = 0; index < handles; index += 1) records.push([reader.u32(), reader.u32()]);
  for (const [offset, page] of records) {
    const found = pages[page];
    check(found !== undefined, "a record handle names a missing page");
    if (!Array.isArray(found)) found.starts.push(offset);
  }
  const decoded = pages.map((page) => (Array.isArray(page) ? undefined : huffman_strings(page)));
  const next = new Array<number>(pages.length).fill(0);
  const parts: string[] = [];
  const ends = new Uint32Array(records.length);
  let length = 0;
  records.forEach(([offset, page], index) => {
    const found = pages[page];
    let text: string | undefined;
    if (Array.isArray(found)) {
      text = found[next[page] ?? 0];
      next[page] = (next[page] ?? 0) + 1;
    } else {
      text = decoded[page]?.get(offset);
    }
    check(text !== undefined, "a string is missing from its page");
    parts.push(text);
    length += text.length;
    ends[index] = length;
  });
  return { encoding: "text", text: parts.join(""), ends };
}

/** A hash dictionary file (2.3.2): its values by identifier. */
function dictionary_values(bytes: Uint8Array): StoredColumnValues {
  const reader = new Reader(bytes);
  const type = reader.i32();
  reader.skip(DICTIONARY_HEADER_BYTES - 4 - 8);
  // 2.3.2.1.1.1: -1 when no hash table follows, as Excel writes every dictionary.
  check(reader.i64() === -1, "a dictionary holds a hash table");
  if (type === XM_TYPE_STRING) return text_dictionary(reader);
  const count = reader.i64();
  const element_size = reader.i32();
  check(element_size === 4 || element_size === 8, "a dictionary element is neither 4 nor 8 bytes");
  const numbers = new Float64Array(count);
  for (let index = 0; index < count; index += 1) {
    if (type === XM_TYPE_REAL) numbers[index] = reader.f64();
    else numbers[index] = element_size === 4 ? reader.i32() : reader.i64();
  }
  return { encoding: "numbers", numbers };
}

/** The data identifier of every row of a column data file (2.3.1, 2.7.3), segment after segment. */
function data_ids(bytes: Uint8Array, segments: readonly Segment[]): Int32Array {
  const reader = new Reader(bytes);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const ids = new Int32Array(segments.reduce((sum, segment) => sum + segment.rows, 0));
  let row = 0;
  for (const segment of segments) {
    check(segment.width >= 1 && segment.width <= 32, "a bit width is outside 1–32");
    const primary_units = reader.i64();
    const primary = reader.at;
    check(segment.primaryWords <= primary_units * 2, "a primary segment uses more than it holds");
    reader.skip(primary_units * 8);
    const sub_units = reader.i64();
    const sub = reader.at;
    reader.skip(sub_units * 8);
    const per_word = Math.floor(BITS_PER_WORD / segment.width);
    const mask = segment.width === 32 ? 0xffffffff : 2 ** segment.width - 1;
    const segment_end = row + segment.rows;
    let packed = 0;
    for (let entry = 0; entry < segment.primaryWords / 2; entry += 1) {
      const value = view.getInt32(primary + entry * 8, true);
      const count = view.getInt32(primary + entry * 8 + 4, true);
      check(count >= 0 && row + count <= segment_end, "a run passes its segment");
      if (value >= 0) {
        ids.fill(value, row, row + count);
        row += count;
        continue;
      }
      check(value === FROM_SUBSEGMENT - packed, "a run of packed rows is out of place");
      check(Math.ceil((packed + count) / per_word) <= sub_units, "a run passes its subsegment");
      for (let repeat = 0; repeat < count; repeat += 1) {
        const word = sub + Math.floor(packed / per_word) * 8;
        const shift = (packed % per_word) * segment.width;
        const low = view.getUint32(word, true);
        let bits: number;
        if (shift + segment.width <= 32) bits = (low >>> shift) & mask;
        else if (shift >= 32) bits = (view.getUint32(word + 4, true) >>> (shift - 32)) & mask;
        else bits = ((low >>> shift) | (view.getUint32(word + 4, true) << (32 - shift))) & mask;
        ids[row] = (bits >>> 0) + segment.min;
        packed += 1;
        row += 1;
      }
    }
    check(row === segment_end, "a segment's runs do not cover its rows");
  }
  return ids;
}

/** The unpacked table stores, dictionaries and column data files of a model part, by file name. */
function store_files(part: Uint8Array, max_bytes: number): Map<string, Uint8Array> {
  const names: string[] = [];
  const contents = readBackupFiles(
    part,
    (path) => {
      const name = path.slice(path.lastIndexOf("\\") + 1);
      // Hierarchy, hash index and relationship files carry `$` in their names.
      const wanted =
        !name.includes("$") &&
        (name.endsWith(".tbl.xml") || name.endsWith(".dictionary") || name.endsWith(".idf"));
      if (wanted) names.push(name);
      return wanted;
    },
    max_bytes,
  );
  check(contents !== undefined, "the model part cannot be read");
  return new Map(names.map((name, index) => [name, contents[index] ?? new Uint8Array()]));
}

function store_file(files: ReadonlyMap<string, Uint8Array>, name: string): Uint8Array {
  const bytes = files.get(name);
  check(bytes !== undefined, `the model has no file ${name}`);
  return bytes;
}

/**
 * The table store of Excel's model table `id`, parsed. Its file name carries
 * a version, `<id>.<version>.tbl.xml`, that each change of the table counts up.
 */
function table_columns(files: ReadonlyMap<string, Uint8Array>, id: string): ColumnStore[] {
  let latest: { version: number; bytes: Uint8Array } | undefined;
  for (const [name, bytes] of files) {
    if (!name.startsWith(`${id}.`) || !name.endsWith(".tbl.xml")) continue;
    const version = name.slice(id.length + 1, -".tbl.xml".length);
    if (!/^\d+$/u.test(version)) continue;
    if (latest === undefined || Number(version) > latest.version) {
      latest = { version: Number(version), bytes };
    }
  }
  check(latest !== undefined, `the model has no table store for ${id}`);
  return column_stores(TEXT.decode(latest.bytes));
}

/**
 * The stored tables of Excel's model tables `tables` (each by its ID and
 * model name), from their table stores: columns, types and row counts.
 * Throws an `Error` naming what could not be read.
 */
export function readStoredTables(
  part: Uint8Array,
  tables: readonly { readonly id: string; readonly name: string }[],
  maxBytes: number,
): StoredTable[] {
  const files = store_files(part, maxBytes);
  return tables.map((table) => {
    const columns = table_columns(files, table.id);
    // Rows that can't be read are found now, while the model can still be kept as written.
    for (const column of columns) data_ids(store_file(files, column.dataFile), column.segments);
    const rows = columns[0]?.segments.reduce((sum, segment) => sum + segment.rows, 0) ?? 0;
    return {
      id: STORED_TABLE_PREFIX + table.id,
      name: table.name,
      rows,
      columns: columns.map((column): StoredTableColumn => ({
        id: column.name,
        name: column.name,
        type: column.type,
      })),
      source: { table: table.id },
    };
  });
}

/** The rows of `tables`, read from the model part `part`. Throws an `Error` naming what could not be read. */
export function decodeStoredTables(
  part: Uint8Array,
  tables: readonly StoredTable[],
  maxBytes: number,
): DecodedStoredTable[] {
  const steps = decodeStoredTableSteps(part, tables, maxBytes);
  for (;;) {
    const step = steps.next();
    if (step.done === true) return step.value;
  }
}

/**
 * {@link decodeStoredTables} one step at a time: it pauses after unpacking
 * the part and after each column, so a caller on the main thread can yield
 * between steps.
 */
export function* decodeStoredTableSteps(
  part: Uint8Array,
  tables: readonly StoredTable[],
  maxBytes: number,
): Generator<void, DecodedStoredTable[]> {
  const files = store_files(part, maxBytes);
  const decoded: DecodedStoredTable[] = [];
  for (const table of tables) {
    yield;
    const stores = new Map(
      table_columns(files, table.source.table).map((column) => [column.name, column]),
    );
    const columns: DecodedStoredColumn[] = [];
    for (const column of table.columns) {
      yield;
      const store = stores.get(column.id);
      check(store !== undefined, `table ${table.name} has no column ${column.id}`);
      const ids = data_ids(store_file(files, store.dataFile), store.segments);
      check(
        ids.length === table.rows,
        `column ${column.id} of ${table.name} has ${ids.length} rows`,
      );
      let values: StoredColumnValues;
      if (store.encoding !== undefined) values = { encoding: "arithmetic", ...store.encoding };
      else if (store.dictionaryFile === undefined)
        values = { encoding: "numbers", numbers: new Float64Array() };
      else values = dictionary_values(store_file(files, store.dictionaryFile));
      columns.push({ id: column.id, ids, values });
    }
    decoded.push({ id: table.id, rows: table.rows, columns });
  }
  return decoded;
}

/** Whether `error` is this reader's account of an unreadable store. */
export function isUnreadableStore(error: unknown): error is Error {
  return error instanceof UnreadableStore;
}
