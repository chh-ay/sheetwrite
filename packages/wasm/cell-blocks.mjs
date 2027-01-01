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
/** Cell kinds of crates/base/src/cell_kind.rs. */
const KIND_NUMBER = 1;
const KIND_STRING = 2;
const KIND_BOOLEAN = 3;
const KIND_FORMULA = 8;
// The layout of crates/document/src/cell_block/bytes.rs.
const BLOCK_TAG = 0x4243_5753;
const BLOCK_VERSION = 1;
const PARTS_CONTENT = 1;
const PARTS_BOTH = 3;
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

/** @param {ArrayBufferView} view */
const bytes_of = (view) => new Uint8Array(view.buffer, view.byteOffset, view.byteLength);

/**
 * A list in runs: one entry when all are the same, and otherwise all of them. An empty
 * list has no run.
 *
 * @param {Uint8Array | Uint32Array | Float64Array} entries
 */
function runs_of(entries) {
  const { length } = entries;
  if (length === 0) return [];

  const first = entries[0];
  return entries.every((entry) => Object.is(entry, first))
    ? [Uint32Array.of(length * 2), entries.subarray(0, 1)]
    : [Uint32Array.of(length * 2 + 1), entries];
}

/** @param {string} reason */
const misfit = (reason) => new RangeError(`Sheetwrite: packCellBlock: ${reason}`);

/**
 * Pack a block of cells. An edit names it as `{ block: 0 }` in `values`.
 * Cell (row, col) is at `col * rows + row`. This checks what the bytes can't
 * show: whether the lists fit together. The engine checks the rest.
 *
 * @param {import("./loader.js").PackedCells} cells
 * @returns {Uint8Array}
 */
export function packCellBlock(cells) {
  const { rows, cols, numbers, texts, styles } = cells;
  const { formulaOffsets = NO_ENTRIES, formulaSources = [] } = cells;
  const kinds = cells.kinds.slice();
  if (kinds.some((kind) => kind > KIND_BOOLEAN)) {
    throw misfit("a kind is above 3; a formula is named in formulaOffsets only");
  }
  if (styles !== undefined && styles.length !== kinds.length) {
    throw misfit("styles needs exactly one entry for each cell");
  }
  if (formulaOffsets.length !== formulaSources.length) {
    throw misfit("formulaOffsets and formulaSources differ in length");
  }
  /** @type {Map<number, number>} */
  const formula_at = new Map();
  formulaOffsets.forEach((offset, formula) => {
    if (offset >= kinds.length || formula_at.has(offset)) {
      throw misfit(`formula ${formula} has no cell of its own`);
    }
    kinds[offset] = KIND_FORMULA;
    formula_at.set(offset, formula);
  });

  const packed_numbers = new Float64Array(kinds.length);
  /** Of a text or a formula its place in the list, and 0 or 1 of a boolean. */
  const indexes = new Uint32Array(kinds.length);
  const strings = [];
  let number_count = 0;
  let index_count = 0;
  for (let cell = 0; cell < kinds.length; cell++) {
    const kind = kinds[cell];
    if (kind === KIND_NUMBER) {
      const value = numbers?.[cell];
      if (value === undefined) throw misfit(`the number at ${cell} isn't in numbers`);
      packed_numbers[number_count++] = value;
    } else if (kind === KIND_STRING) {
      const text = texts?.[cell];
      if (typeof text !== "string") throw misfit(`the text at ${cell} isn't in texts`);
      indexes[index_count++] = strings.push(text) - 1;
    } else if (kind === KIND_FORMULA) {
      indexes[index_count++] = formula_at.get(cell) ?? 0;
    } else if (kind === KIND_BOOLEAN) {
      const value = numbers?.[cell];
      if (value !== 0 && value !== 1) {
        throw misfit(`the boolean at ${cell} isn't 0 or 1 in numbers`);
      }
      indexes[index_count++] = value;
    }
  }

  const formula_texts = Uint32Array.from(
    formulaSources,
    (_source, formula) => strings.length + formula,
  );
  const { textBuf: text_buf, textOffsets: text_offsets } = packTexts([
    ...strings,
    ...formulaSources,
  ]);
  const text_lengths = text_offsets.subarray(1).map((end, text) => end - (text_offsets[text] ?? 0));
  const parts = [
    Uint32Array.of(BLOCK_TAG, BLOCK_VERSION, rows, cols),
    Uint8Array.of(styles === undefined ? PARTS_CONTENT : PARTS_BOTH),
    ...runs_of(kinds),
    ...runs_of(packed_numbers.subarray(0, number_count)),
    ...runs_of(indexes.subarray(0, index_count)),
    Uint32Array.of(formula_texts.length),
    ...runs_of(formula_texts),
    // No formula was entered with Ctrl+Shift+Enter, and none has a saved result.
    Uint32Array.of(0, 0),
    Uint32Array.of(text_buf.length),
    text_buf,
    Uint32Array.of(text_lengths.length),
    ...runs_of(text_lengths),
    ...(styles === undefined ? [] : runs_of(styles)),
  ];

  const bytes = new Uint8Array(parts.reduce((length, part) => length + part.byteLength, 0));
  let at = 0;
  for (const part of parts) {
    bytes.set(bytes_of(part), at);
    at += part.byteLength;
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
