/*
 * The VertiPaq column store of an Excel data model ([MS-XLDM] 2.3, 2.4, 2.7):
 * data identifiers, dictionaries and the `.idf` files built from them.
 *
 * Every column is hash encoded (2.3): each distinct value gets a data
 * identifier, the dictionary maps identifiers back to values, and the column
 * data file holds one identifier per row. Excel value-encodes some numeric
 * columns instead, which needs a hash index (2.3.3); hash encoding is valid
 * for every type and needs none.
 *
 * Identifier numbering is not in [MS-XLDM]; it was read from the parts Excel
 * 16.0.20625 writes: 0 and 1 are reserved, 2 is the blank (null) value, and
 * the distinct values get 3, 4, … in the order they first appear.
 */

/** A cell value of a model column; `null` is a blank. */
export type ModelValue = string | number | boolean | null;

/** The identifier of the blank value. */
const BLANK_DATA_ID = 2;
/** The identifier of the first distinct value. */
export const FIRST_DATA_ID = 3;

/** 2.3.2.1.3.1 XM_TYPE. */
export const XM_TYPE_LONG = 0;
export const XM_TYPE_REAL = 1;
export const XM_TYPE_STRING = 2;
export type DictionaryType = typeof XM_TYPE_LONG | typeof XM_TYPE_REAL | typeof XM_TYPE_STRING;

/** Bit widths of XMRENoSplit compression (2.7.1.1–2.7.1.14). */
const BIT_WIDTHS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 16, 21, 32] as const;
/** Rows of a column segment: Excel cuts a table's columns into segments of 1,048,576 rows. */
export const SEGMENT_ROWS = 1_048_576;
/** 2.7.3: the primary segment of a column data file, in 8-byte units (Excel's allocation). */
const PRIMARY_SEGMENT_UNITS = 16;

/** A column's values as hash-encoding data identifiers. */
export interface HashEncodedColumn {
  /** The data identifier of each row. */
  readonly rowIds: Int32Array;
  /** The distinct values, the first one having identifier `FIRST_DATA_ID`. */
  readonly values: readonly (string | number | boolean)[];
  readonly hasBlanks: boolean;
  /** Data identifiers in sort order, the blank first (the hierarchy positions, 2.4.1). */
  readonly sortedIds: Int32Array;
}

/** Growable little-endian byte buffer. */
class ByteWriter {
  private bytes = new Uint8Array(256);
  private view = new DataView(this.bytes.buffer);
  private length = 0;

  private reserve(count: number): number {
    const start = this.length;
    if (start + count > this.bytes.length) {
      const grown = new Uint8Array(Math.max(this.bytes.length * 2, start + count));
      grown.set(this.bytes.subarray(0, start));
      this.bytes = grown;
      this.view = new DataView(grown.buffer);
    }
    this.length += count;
    return start;
  }

  // Each write reserves first: growing replaces `bytes` and `view`.
  u8(value: number): this {
    const offset = this.reserve(1);
    this.view.setUint8(offset, value);
    return this;
  }

  i32(value: number): this {
    const offset = this.reserve(4);
    this.view.setInt32(offset, value, true);
    return this;
  }

  /** An 8-byte integer from a safe integer (negative ones as two's complement). */
  i64(value: number): this {
    const offset = this.reserve(8);
    this.view.setBigInt64(offset, BigInt(value), true);
    return this;
  }

  f64(value: number): this {
    const offset = this.reserve(8);
    this.view.setFloat64(offset, value, true);
    return this;
  }

  raw(bytes: Uint8Array): this {
    const offset = this.reserve(bytes.length);
    this.bytes.set(bytes, offset);
    return this;
  }

  zeros(count: number): this {
    this.reserve(count);
    return this;
  }

  finish(): Uint8Array {
    return this.bytes.slice(0, this.length);
  }
}

/** Key under which two values are one dictionary entry: text compares without case. */
function value_key(value: string | number | boolean): string {
  if (typeof value === "string") return `s${value.toLowerCase()}`;
  return `${typeof value}${String(value)}`;
}

const TEXT_ORDER = new Intl.Collator("en-US", { sensitivity: "accent" });

function compare_values(left: string | number | boolean, right: string | number | boolean): number {
  if (typeof left === "string" && typeof right === "string") return TEXT_ORDER.compare(left, right);
  return Number(left) - Number(right);
}

/** Data identifiers of `values` (`FIRST_DATA_ID` first) in sort order, the blank first when `has_blanks`. */
function sorted_ids(
  values: readonly (string | number | boolean)[],
  has_blanks: boolean,
): Int32Array {
  const offset = has_blanks ? 1 : 0;
  const sorted = new Int32Array(values.length + offset);
  if (has_blanks) sorted[0] = BLANK_DATA_ID;
  let ordered = true;
  for (let index = 1; index < values.length && ordered; index += 1) {
    ordered = compare_values(values[index - 1] ?? 0, values[index] ?? 0) <= 0;
  }
  const order = sorted.subarray(offset);
  for (let index = 0; index < values.length; index += 1) order[index] = FIRST_DATA_ID + index;
  // Dictionaries kept in value order, as a value encoding's are, need no sort.
  if (!ordered) {
    order.sort((left, right) =>
      compare_values(values[left - FIRST_DATA_ID] ?? 0, values[right - FIRST_DATA_ID] ?? 0),
    );
  }
  return sorted;
}

/** Assign hash-encoding data identifiers to a column's values. */
export function hashEncode(values: readonly ModelValue[]): HashEncodedColumn {
  const row_ids = new Int32Array(values.length);
  const distinct: (string | number | boolean)[] = [];
  const ids = new Map<string, number>();
  let has_blanks = false;
  for (const [row, value] of values.entries()) {
    if (value === null) {
      has_blanks = true;
      row_ids[row] = BLANK_DATA_ID;
      continue;
    }
    const key = value_key(value);
    let id = ids.get(key);
    if (id === undefined) {
      id = FIRST_DATA_ID + distinct.length;
      ids.set(key, id);
      distinct.push(value);
    }
    row_ids[row] = id;
  }
  return {
    rowIds: row_ids,
    values: distinct,
    hasBlanks: has_blanks,
    sortedIds: sorted_ids(distinct, has_blanks),
  };
}

/**
 * A column already given as data identifiers: `rowIds` name the blank or a
 * value of `values`, the first one having `FIRST_DATA_ID`, as a column of
 * Excel's model stores them. Each distinct value is one entry of `values`.
 */
export function idEncoded(
  rowIds: Int32Array,
  values: readonly (string | number | boolean)[],
): HashEncodedColumn {
  const has_blanks = rowIds.includes(BLANK_DATA_ID);
  return { rowIds, values, hasBlanks: has_blanks, sortedIds: sorted_ids(values, has_blanks) };
}

/** The highest data identifier of a column (`FIRST_DATA_ID - 1` when it has no values). */
export function maxDataId(column: HashEncodedColumn): number {
  return FIRST_DATA_ID + column.values.length - 1;
}

/** The narrowest XMRENoSplit width that holds `range` (the largest value minus Min). */
function bit_width(range: number): number {
  for (const width of BIT_WIDTHS) {
    if (range < 2 ** width) return width;
  }
  return 32;
}

/**
 * Bit-packed values (2.7.1): `values - min` in `width` bits, low bits first,
 * `floor(64 / width)` values per 8-byte word. Excel allocates one word more
 * than the values fill (`floor(count / perWord) + 1`), and so does this.
 */
function bit_packed(values: ArrayLike<number>, min: number, width: number): Uint8Array {
  const per_word = Math.floor(64 / width);
  const words = Math.floor(values.length / per_word) + 1;
  // Each 8-byte word as its low and high 4-byte halves, little-endian.
  const halves = new Uint32Array(words * 2);
  let word = 0;
  let shift = 0;
  for (let index = 0; index < values.length; index += 1) {
    const value = ((values[index] ?? min) - min) >>> 0;
    const low = word * 2;
    if (shift < 32) {
      halves[low] = ((halves[low] ?? 0) | (value << shift)) >>> 0;
      // The bits past the low half go to the high half.
      if (shift + width > 32) halves[low + 1] = value >>> (32 - shift);
    } else {
      halves[low + 1] = ((halves[low + 1] ?? 0) | (value << (shift - 32))) >>> 0;
    }
    shift += width;
    if (shift === per_word * width) {
      word += 1;
      shift = 0;
    }
  }
  return new Uint8Array(halves.buffer);
}

/** A segment (2.3.1.1): its size in 8-byte units, then its bytes. */
function append_segment(writer: ByteWriter, segment: Uint8Array): void {
  writer.i64(segment.length / 8).raw(segment);
}

/** The XMHybridRLE primary segment with one bit-packing entry for `count` rows (2.7.3). */
function primary_segment(count: number): Uint8Array {
  const segment = new ByteWriter().i32(-1).i32(count);
  return segment.zeros(PRIMARY_SEGMENT_UNITS * 8 - 8).finish();
}

/** The rows of each segment of a table of `rowCount` rows: full segments, then the rest. */
export function segmentRows(rowCount: number): number[] {
  const rows: number[] = [];
  for (let start = 0; start < rowCount; start += SEGMENT_ROWS) {
    rows.push(Math.min(SEGMENT_ROWS, rowCount - start));
  }
  return rows.length > 0 ? rows : [0];
}

/** One segment of a column data file, as its metadata describes it. */
export interface PackedSegment {
  readonly rows: number;
  /** XMRENoSplit `Min`: the segment's lowest identifier, blank included. */
  readonly min: number;
  readonly width: number;
  /** The lowest and highest identifiers of its values (`FIRST_DATA_ID` and the blank's without values). */
  readonly minId: number;
  readonly maxId: number;
  readonly hasBlanks: boolean;
}

/** The compression of a column data file, as its metadata names it. */
export interface PackedColumn {
  readonly file: Uint8Array;
  readonly segments: readonly PackedSegment[];
}

/**
 * A column data file (2.3.1): one XMHybridRLE segment per `SEGMENT_ROWS`
 * rows, each with its own bit width, whose primary segment points every row
 * at the bit-packed subsegment. RLE runs are optional (2.7.3), so none are
 * written.
 */
export function columnDataFile(rowIds: Int32Array): PackedColumn {
  const writer = new ByteWriter();
  const segments: PackedSegment[] = [];
  let start = 0;
  for (const rows of segmentRows(rowIds.length)) {
    const ids = rowIds.subarray(start, start + rows);
    start += rows;
    let min = rows === 0 ? BLANK_DATA_ID : Number.POSITIVE_INFINITY;
    let max = BLANK_DATA_ID;
    let min_id = Number.POSITIVE_INFINITY;
    let has_blanks = false;
    for (const id of ids) {
      if (id < min) min = id;
      if (id > max) max = id;
      if (id === BLANK_DATA_ID) has_blanks = true;
      else if (id < min_id) min_id = id;
    }
    const width = bit_width(max - min);
    append_segment(writer, primary_segment(rows));
    append_segment(writer, bit_packed(ids, min, width));
    segments.push({
      rows,
      min,
      width,
      minId: Number.isFinite(min_id) ? min_id : FIRST_DATA_ID,
      maxId: max,
      hasBlanks: has_blanks,
    });
  }
  return { file: writer.finish(), segments };
}

/**
 * The RowNumber column data file (2.3.4, 2.7.3.16): per segment, its row
 * count and an empty subsegment.
 */
export function rowNumberFile(rowCount: number): Uint8Array {
  const writer = new ByteWriter();
  for (const rows of segmentRows(rowCount)) {
    append_segment(writer, primary_segment(rows));
    writer.i64(0);
  }
  return writer.finish();
}

/** One XMRENoSplit<32> segment of a system-generated file (2.4). */
function append_int32_segment(writer: ByteWriter, values: ArrayLike<number>): void {
  append_segment(writer, bit_packed(values, 0, 32));
}

/**
 * The hierarchy table of a column (2.4.1, 2.4.2): `records` rows (one per
 * data identifier, 0 through the highest), in segments of one row per
 * hierarchy position.
 */
export interface HierarchyLayout {
  readonly records: number;
  readonly recordsPerSegment: number;
  readonly segments: number;
}

export function hierarchyLayout(column: HashEncodedColumn): HierarchyLayout {
  const records = maxDataId(column) + 1;
  const records_per_segment = Math.max(1, column.sortedIds.length);
  return {
    records,
    recordsPerSegment: records_per_segment,
    segments: Math.ceil(records / records_per_segment),
  };
}

function segmented_file(values: Int32Array, layout: HierarchyLayout): Uint8Array {
  const writer = new ByteWriter();
  for (let segment = 0; segment < layout.segments; segment += 1) {
    const start = segment * layout.recordsPerSegment;
    append_int32_segment(writer, values.subarray(start, start + layout.recordsPerSegment));
  }
  return writer.finish();
}

/** POS_TO_ID (2.4.1): the data identifier at each sorted position; rows past the last position are 0. */
export function positionToIdFile(column: HashEncodedColumn, layout: HierarchyLayout): Uint8Array {
  const values = new Int32Array(layout.records);
  values.set(column.sortedIds.subarray(0, layout.records));
  return segmented_file(values, layout);
}

/**
 * ID_TO_POS (2.4.2): the sorted position of each data identifier. The
 * reserved identifier 1 holds the position count, as Excel writes it.
 */
export function idToPositionFile(column: HashEncodedColumn, layout: HierarchyLayout): Uint8Array {
  const values = new Int32Array(layout.records);
  for (const [position, id] of column.sortedIds.entries()) values[id] = position;
  if (layout.records > 1) values[1] = column.sortedIds.length;
  return segmented_file(values, layout);
}

/**
 * The table store of a user hierarchy (Excel's `U$<table>$<hierarchy>`):
 * one record per member, the members of each level after those of the
 * level above, each level's members ordered by their parent's position,
 * then by their own value's sort position. A member is a distinct path of
 * values from the top level down, as rows hold them.
 */
export interface UserHierarchyStore {
  /** The position of each level's first member. */
  readonly levelStarts: readonly number[];
  /** Each member's data identifier in its level's column. */
  readonly multiLevelIds: Int32Array;
  /** Each member's parent's position; -1 on the top level. */
  readonly parentPositions: Int32Array;
  /** Each member's first child's position; -1 for a leaf. */
  readonly firstChildPositions: Int32Array;
  /** Each member's number of children; -1 for a leaf, as Excel writes it. */
  readonly childCounts: Int32Array;
}

/** One member while its level is ordered: its parent's position and its data identifier. */
interface LevelMember {
  readonly parent: number;
  readonly id: number;
  readonly rank: number;
}

/** The members of one level, from each row's parent position and data identifier. */
function level_members(
  column: HashEncodedColumn,
  parents: Int32Array,
): { members: LevelMember[]; keys: Float64Array } {
  const ranks = new Int32Array(maxDataId(column) + 1);
  for (const [position, id] of column.sortedIds.entries()) ranks[id] = position;
  // A member's key, parent first: identifiers fit below `span`.
  const span = maxDataId(column) + 1;
  const keys = new Float64Array(column.rowIds.length);
  const seen = new Set<number>();
  const members: LevelMember[] = [];
  for (const [row, id] of column.rowIds.entries()) {
    const parent = parents[row] ?? -1;
    const key = (parent + 1) * span + id;
    keys[row] = key;
    if (seen.has(key)) continue;
    seen.add(key);
    members.push({ parent, id, rank: ranks[id] ?? 0 });
  }
  members.sort((left, right) => left.parent - right.parent || left.rank - right.rank);
  return { members, keys };
}

export function userHierarchyStore(levels: readonly HashEncodedColumn[]): UserHierarchyStore {
  const rows = levels[0]?.rowIds.length ?? 0;
  let row_parents = new Int32Array(rows).fill(-1);
  const level_starts: number[] = [];
  const ids: number[] = [];
  const parents: number[] = [];
  for (const column of levels) {
    const { members, keys } = level_members(column, row_parents);
    const start = ids.length;
    level_starts.push(start);
    const positions = new Map<number, number>();
    const span = maxDataId(column) + 1;
    for (const [index, member] of members.entries()) {
      positions.set((member.parent + 1) * span + member.id, start + index);
      ids.push(member.id);
      parents.push(member.parent);
    }
    const next = new Int32Array(rows);
    for (const [row, key] of keys.entries()) next[row] = positions.get(key) ?? -1;
    row_parents = next;
  }
  const first_children = new Int32Array(ids.length).fill(-1);
  const child_counts = new Int32Array(ids.length);
  for (const [position, parent] of parents.entries()) {
    if (parent < 0) continue;
    if (first_children[parent] === -1) first_children[parent] = position;
    child_counts[parent] = (child_counts[parent] ?? 0) + 1;
  }
  for (const [position, count] of child_counts.entries()) {
    if (count === 0) child_counts[position] = -1;
  }
  return {
    levelStarts: level_starts,
    multiLevelIds: Int32Array.from(ids),
    parentPositions: Int32Array.from(parents),
    firstChildPositions: first_children,
    childCounts: child_counts,
  };
}

/** A column of a user hierarchy's table store: one XMRENoSplit<32> segment over `min`. */
export function userHierarchyColumnFile(values: Int32Array, min: number): Uint8Array {
  const writer = new ByteWriter();
  append_segment(writer, bit_packed(values, min, 32));
  return writer.finish();
}

/**
 * The relationship index (2.4.3): for each data identifier of the many-side
 * column, the row of the one-side table with that key, or -1.
 */
export interface RelationshipIndex {
  readonly file: Uint8Array;
  readonly records: number;
  readonly width: number;
}

export function relationshipIndexFile(rows: Int32Array): RelationshipIndex {
  let max = 0;
  for (const row of rows) max = Math.max(max, row);
  const width = bit_width(max + 1);
  const writer = new ByteWriter();
  append_segment(writer, bit_packed(rows, -1, width));
  return { file: writer.finish(), records: rows.length, width };
}

/** The five hash elements every dictionary starts with (2.3.3.1.1), as Excel writes them. */
function append_hash_elements(writer: ByteWriter, type: DictionaryType, entry_size: number): void {
  // XM_HASH_ALGORITHM_FAST_CI for text (2.3.3.1.4.2), XM_INVALID otherwise.
  writer.i32(type === XM_TYPE_STRING ? 1 : -1);
  const hash_bin_size = 64;
  // 2.3.3.1.4.6: (64 - (8 + 4)) / HashEntry size.
  const local_entries = Math.floor((hash_bin_size - 12) / entry_size);
  writer.i32(entry_size).i32(hash_bin_size).i32(local_entries);
  // XM_HASH_BIN_VECTOR_INVALID_BIN_COUNT: no hash table follows (2.3.2.1.1.1).
  writer.i64(-1);
}

/** Whether every value of an integer dictionary fits 4 bytes (`OperatingOn32`, 2.5.2.21.1). */
export function fitsInt32(values: readonly (string | number | boolean)[]): boolean {
  return values.every((value) => {
    const number = Number(value);
    return number >= -(2 ** 31) && number < 2 ** 31;
  });
}

/**
 * A dictionary file (2.3.2): the distinct values in identifier order. An
 * integer dictionary holds 4-byte values when all fit, else 8-byte ones; a
 * real dictionary holds doubles; a string dictionary holds one uncompressed
 * page (2.3.2.1.2.4.1).
 */
export function dictionaryFile(
  type: DictionaryType,
  values: readonly (string | number | boolean)[],
): Uint8Array {
  const writer = new ByteWriter().i32(type);
  if (type === XM_TYPE_STRING) return string_dictionary(writer, values.map(String));
  // HashEntry: a 4-byte hash and the key (2.3.3.1.4.5). Excel 16.0.20625 refuses a dictionary
  // whose 8-byte key entries are 12 bytes, as the packed structure would be: the key is
  // aligned, so those entries take 16 bytes.
  const narrow = type === XM_TYPE_LONG && fitsInt32(values);
  const element_size = narrow ? 4 : 8;
  append_hash_elements(writer, type, narrow ? 8 : 16);
  writer.i64(values.length).i32(element_size);
  for (const value of values) {
    const number = Number(value);
    if (type === XM_TYPE_REAL) writer.f64(number);
    else if (narrow) writer.i32(number);
    else writer.i64(number);
  }
  return writer.finish();
}

const STRING_STORE_BEGIN = 0xaabbccdd | 0;
const STRING_STORE_END = 0xabcdabcd | 0;

function string_dictionary(writer: ByteWriter, strings: readonly string[]): Uint8Array {
  append_hash_elements(writer, XM_TYPE_STRING, 8);
  const longest = strings.reduce((length, text) => Math.max(length, text.length), 0);
  // 2.3.2.1.2.3: string count, compressed flag, longest string, page count. Excel sets the
  // store's compressed flag even when no page is compressed, so this does too.
  writer.i64(strings.length).u8(1).i64(longest).i64(1);
  // 2.3.2.1.2.4: page mask, has-nulls flag, first record handle, string count, compressed flag.
  writer.i64(0).u8(0).i64(0).i64(strings.length).u8(0).i32(STRING_STORE_BEGIN);
  const characters = strings.reduce((count, text) => count + text.length + 1, 0);
  // 2.3.2.1.2.4.1: remaining room, used characters, buffer size in bytes.
  writer
    .i64(0)
    .i64(characters)
    .i64(characters * 2);
  const offsets: number[] = [];
  let offset = 0;
  for (const text of strings) {
    offsets.push(offset);
    for (let index = 0; index < text.length; index += 1) {
      const unit = text.charCodeAt(index);
      writer.u8(unit & 0xff).u8(unit >>> 8);
    }
    writer.u8(0).u8(0);
    offset += text.length + 1;
  }
  writer.i32(STRING_STORE_END);
  // 2.3.2.1.2.5: record handles, each a character offset and a page (2.3.2.1.3.5).
  writer.i64(strings.length).i32(8);
  for (const start of offsets) writer.i32(start).i32(0);
  return writer.finish();
}
