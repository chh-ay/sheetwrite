// Plain-value functions for the engine's cell block calls. The raw calls move
// the text of a block across the WASM boundary as one UTF-8 buffer instead of
// one JavaScript string per cell; these functions take one string per cell and
// build that buffer. Core packs its blocks with `packTexts` too, so the
// encoding has one implementation. Each function takes the store it calls and
// this file imports nothing, so a bundle keeps only the functions it uses.

const TEXT_ENCODER = new TextEncoder();
/** Worst-case UTF-8 bytes of one UTF-16 code unit. */
const MAX_UTF8_BYTES_PER_CODE_UNIT = 3;
/** Strings joined per `encodeInto` call, which bounds the temporary joined string. */
const TEXT_PACK_CHUNK = 65_536;
const NON_ASCII = /[^\0-\x7f]/;
// Cell kinds of crates/base/src/cell_kind.rs.
const KIND_EMPTY = 0;
const KIND_NUMBER = 1;
/** The kind of a text cell in the block calls. */
const KIND_STRING = 2;
const KIND_FORMULA = 8;
const NO_ENTRIES = /* @__PURE__ */ new Uint32Array(0);

/**
 * Pack strings into one UTF-8 buffer, as the block calls take their text.
 *
 * Text crosses into WASM once per block instead of once per cell: `textBuf`
 * holds every string after the previous one, and string `n` owns bytes
 * `textOffsets[n]` to `textOffsets[n + 1]`, so the engine slices the buffer
 * and never encodes again.
 *
 * @param {readonly string[]} texts
 * @returns {{ textBuf: Uint8Array, textOffsets: Uint32Array }}
 */
export function packTexts(texts) {
  // Start of each string, plus the packed length as the final entry.
  const offsets = new Uint32Array(texts.length + 1);
  let bytes = new Uint8Array(0);
  let written = 0;
  for (let start = 0; start < texts.length; start += TEXT_PACK_CHUNK) {
    const end = Math.min(texts.length, start + TEXT_PACK_CHUNK);
    // One encode per chunk: ASCII strings take one byte per code unit, so the
    // offsets follow from their lengths.
    const joined = texts.slice(start, end).join("");
    const ascii = !NON_ASCII.test(joined);
    const required = written + joined.length * (ascii ? 1 : MAX_UTF8_BYTES_PER_CODE_UNIT);
    if (required > bytes.length) {
      const grown = new Uint8Array(Math.max(required, bytes.length * 2));
      grown.set(bytes.subarray(0, written));
      bytes = grown;
    }

    if (ascii) {
      for (let index = start; index < end; index++) {
        offsets[index] = written;
        written += (texts[index] ?? "").length;
      }
      TEXT_ENCODER.encodeInto(joined, bytes.subarray(offsets[start] ?? 0, written));
      continue;
    }

    for (let index = start; index < end; index++) {
      offsets[index] = written;
      written += TEXT_ENCODER.encodeInto(texts[index] ?? "", bytes.subarray(written)).written;
    }
  }
  offsets[texts.length] = written;
  return { textBuf: bytes.subarray(0, written), textOffsets: offsets };
}

/**
 * The packed text of the text cells of `kinds`, in order; `texts` holds one
 * entry per cell.
 *
 * @param {Uint8Array} kinds
 * @param {readonly (string | undefined)[] | undefined} texts
 */
function pack_cell_texts(kinds, texts) {
  const strings = [];
  for (let index = 0; index < kinds.length; index++) {
    if (kinds[index] === KIND_STRING) strings.push(texts?.[index] ?? "");
  }
  return packTexts(strings);
}

// The layout of crates/document/src/cell_block/bytes.rs.
const BLOCK_TAG = 0x4243_5753;
const BLOCK_VERSION = 1;
const PARTS_CONTENT = 1;
const PARTS_BOTH = 3;
const UINT32_BYTES = 4;

/** @param {readonly number[]} values */
function uint32_bytes(values) {
  const bytes = new Uint8Array(values.length * UINT32_BYTES);
  const view = new DataView(bytes.buffer);
  values.forEach((value, index) => view.setUint32(index * UINT32_BYTES, value, true));
  return bytes;
}

/**
 * A list as one run that holds all its entries. An empty list has no run.
 *
 * @param {Uint8Array | Uint32Array | Float64Array} entries
 */
function one_run(entries) {
  if (entries.length === 0) return [];

  const { buffer, byteOffset: start, byteLength: length } = entries;
  return [uint32_bytes([entries.length * 2 + 1]), new Uint8Array(buffer, start, length)];
}

/**
 * Pack a block of cells for an edit, which names it as `{ block: 0 }` in
 * `values`. Cell (row, col) is at `col * rows + row`. What the cells hold
 * is checked by the engine.
 *
 * @param {import("./loader.js").PackedCells} cells
 * @returns {Uint8Array}
 */
export function packCellBlock(cells) {
  const { rows, cols, styles, formulaOffsets = NO_ENTRIES, formulaSources = [] } = cells;
  const kinds = cells.kinds.slice();
  /** @type {Map<number, number>} */
  const formula_at = new Map();
  formulaOffsets.forEach((offset, formula) => {
    kinds[offset] = KIND_FORMULA;
    formula_at.set(offset, formula);
  });

  const numbers = new Float64Array(kinds.length);
  const places = new Uint32Array(kinds.length);
  const strings = [];
  let number_count = 0;
  let place_count = 0;
  for (let index = 0; index < kinds.length; index++) {
    const kind = kinds[index];
    if (kind === KIND_EMPTY) continue;
    const number = cells.numbers?.[index] ?? 0;
    if (kind === KIND_NUMBER) {
      numbers[number_count++] = number;
      continue;
    }

    let place = number;
    if (kind === KIND_STRING) place = strings.push(cells.texts?.[index] ?? "") - 1;
    else if (kind === KIND_FORMULA) place = formula_at.get(index) ?? 0;
    places[place_count++] = place;
  }

  const text_count = strings.length;
  const formula_texts = Uint32Array.from(formulaSources, (_, formula) => text_count + formula);
  const { textBuf: text_buf, textOffsets: text_offsets } = packTexts([
    ...strings,
    ...formulaSources,
  ]);
  const lengths = text_offsets.subarray(1).map((end, index) => end - (text_offsets[index] ?? 0));
  const parts = [
    uint32_bytes([BLOCK_TAG, BLOCK_VERSION, rows, cols]),
    Uint8Array.of(styles ? PARTS_BOTH : PARTS_CONTENT),
    ...one_run(kinds),
    ...one_run(numbers.subarray(0, number_count)),
    ...one_run(places.subarray(0, place_count)),
    uint32_bytes([text_buf.length]),
    text_buf,
    uint32_bytes([lengths.length]),
    ...one_run(lengths),
    uint32_bytes([formula_texts.length]),
    ...one_run(formula_texts),
    // Neither saved results nor held spills, which only the engine knows.
    uint32_bytes([0]),
    ...(styles ? one_run(styles) : []),
  ];

  const bytes = new Uint8Array(parts.reduce((length, part) => length + part.length, 0));
  let at = 0;
  for (const part of parts) {
    bytes.set(part, at);
    at += part.length;
  }
  return bytes;
}

/**
 * Write one block of cells with `setSparseBlock`; text cells take their text
 * from `cells.texts`.
 *
 * @param {Pick<import("./pkg/sheetwrite_wasm.js").CellStore, "setSparseBlock">} store
 * @param {number} sheet
 * @param {import("./loader.js").SparseCellBlock} cells
 * @returns {number}
 */
export function setSparseCells(store, sheet, cells) {
  const { kinds } = cells;
  const { textBuf: text_buf, textOffsets: text_offsets } = pack_cell_texts(kinds, cells.texts);
  return store.setSparseBlock(
    sheet,
    cells.row,
    cells.col,
    cells.rows,
    cells.cols,
    cells.offsets,
    kinds,
    cells.numbers ?? new Float64Array(kinds.length),
    text_buf,
    text_offsets,
    cells.styles ?? new Uint32Array(kinds.length),
    cells.formulaOffsets ?? NO_ENTRIES,
    cells.formulaSources ?? [],
  );
}

/**
 * Write one row-major block of cells with `setBlockPacked`.
 *
 * @param {Pick<import("./pkg/sheetwrite_wasm.js").CellStore, "setBlockPacked">} store
 * @param {number} sheet
 * @param {import("./loader.js").CellBlock} cells
 * @returns {number}
 */
export function setBlockCells(store, sheet, cells) {
  const { kinds } = cells;
  const { textBuf: text_buf, textOffsets: text_offsets } = pack_cell_texts(kinds, cells.texts);
  return store.setBlockPacked(
    sheet,
    cells.row,
    cells.col,
    cells.rows,
    cells.cols,
    kinds,
    cells.numbers ?? new Float64Array(kinds.length),
    text_buf,
    text_offsets,
    cells.styles ?? new Uint32Array(kinds.length),
    cells.formulaOffsets ?? NO_ENTRIES,
    cells.formulaSources ?? [],
  );
}

/**
 * Write one column-major block of cells with `setColumnBlockPacked`.
 *
 * @param {Pick<import("./pkg/sheetwrite_wasm.js").CellStore, "setColumnBlockPacked">} store
 * @param {number} sheet
 * @param {import("./loader.js").CellBlock} cells
 * @returns {number}
 */
export function setColumnBlockCells(store, sheet, cells) {
  const { kinds } = cells;
  const { textBuf: text_buf, textOffsets: text_offsets } = pack_cell_texts(kinds, cells.texts);
  return store.setColumnBlockPacked(
    sheet,
    cells.row,
    cells.col,
    cells.rows,
    cells.cols,
    kinds,
    cells.numbers ?? new Float64Array(kinds.length),
    text_buf,
    text_offsets,
    cells.styles ?? new Uint32Array(kinds.length),
    cells.formulaOffsets ?? NO_ENTRIES,
    cells.formulaSources ?? [],
  );
}
