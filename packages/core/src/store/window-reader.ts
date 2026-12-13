import type { CellStore, SourceSnapshot, WindowView } from "@sheetwrite/wasm";

import { cellErrorCode } from "../cell-error.js";
import type { ConditionalPaint } from "../conditional-draw.js";
import {
  isFormulaPredicate,
  isVisualPredicate,
  MAX_CONDITIONAL_FORMAT_RULES,
  preloadConditionalModules,
} from "../conditional-format.js";
import { conditionalFormulas, conditionalPaint } from "../conditional-paint-loader.js";
import { requestPaintModule } from "../lazy-paint.js";
import { pivotValueNumberFormat } from "../pivot-calculations.js";
import {
  type PivotAxisFormats,
  type PivotLabelLayout,
  pivotAxisFormats,
  pivotLabelFormat,
  pivotNeedsRowDepths,
} from "../pivot-labels.js";
import type { StyleDictionary } from "../style-dictionary.js";
import type { CellErrorCode, CellScalar, CellStyle, ConditionalFormatRule } from "../types/cell.js";
import type { Range, SheetId } from "../types/coordinates.js";
import type { PivotDefinition } from "../types/pivot.js";
import type { ResourceOwnerBytes, VisibleWindowView } from "../types/store.js";
import { utf8ByteLength } from "../utf8.js";
import { pivotStatusAt } from "./pivot-status.js";
import type { SheetRegistry } from "./sheet-registry.js";
import {
  ERROR_SENTINELS,
  KIND_BOOL,
  KIND_ERROR,
  KIND_EMPTY,
  KIND_NUMBER,
  KIND_STRING,
  NO_STRING,
  PERSISTED_SOURCE_FORMULA,
  PERSISTED_SOURCE_NONE,
  PERSISTED_SOURCE_REFERENCE,
  CONDITIONAL_GREATER_THAN,
  CONDITIONAL_LESS_THAN,
  CONDITIONAL_EQUAL_NUMBER,
  CONDITIONAL_EQUAL_STRING,
  CONDITIONAL_EQUAL_EMPTY,
  CONDITIONAL_CONTAINS,
  CONDITIONAL_FORMULA,
  CONDITIONAL_TOP,
  CONDITIONAL_AVERAGE,
  CONDITIONAL_DUPLICATES,
  CONDITIONAL_SCALE,
  CONDITIONAL_MATCH_CASE,
  CONDITIONAL_STOP_IF_TRUE,
  CONDITIONAL_PERCENT,
  CONDITIONAL_LOW,
  CONDITIONAL_OR_EQUAL,
  CONDITIONAL_UNIQUE,
  CONDITIONAL_HAS_RULES,
  CONDITIONAL_RULES_UPDATED,
  CONDITIONAL_HAS_SCALES,
} from "./wire-tags.js";

const EMPTY_CONDITIONAL_VALUES = new Float64Array(0);
const EMPTY_PIN_COLUMNS = new Uint32Array(0);
// Kept independent from the worker cache cap so each thread can be tuned separately.
const STRING_CACHE_CAP = 65_536;
const WINDOW_SCRATCH_MAX_REUSE = 65_536;
const UTF8_DECODER = new TextDecoder();
/** First size of the buffer a sheet's formula UTF-8 collects in; it doubles as it fills. */
const INITIAL_SOURCE_BYTES = 4_096;
const DEFAULT_HYPERLINK_STYLE: CellStyle = { color: "#0563C1", underline: true };
/** The formula a rule is sent as while the formulas of its kind load: it holds nowhere. */
const NEVER_HOLDS = "=FALSE";

const WINDOW_PACKED_MAGIC = 0x3157_4e53;
/** Version 2 lists the rules that reach the window before the conditional masks. */
const WINDOW_PACKED_VERSION = 2;
const WINDOW_PACKED_HEADER_BYTES = 10 * Uint32Array.BYTES_PER_ELEMENT;

/** `bytes`, or a copy at least `needed` bytes long, twice as long as `bytes` at least. */
function with_capacity(bytes: Uint8Array, needed: number): Uint8Array {
  if (needed <= bytes.length) return bytes;
  const grown = new Uint8Array(Math.max(needed, bytes.length * 2));
  grown.set(bytes);
  return grown;
}

export interface DecodedPackedWindow {
  readonly nRows: number;
  readonly nCols: number;
  readonly kinds: Uint8Array;
  readonly numbers: Float64Array;
  readonly stringIds: Uint32Array;
  readonly stringIndex: Int32Array;
  readonly styleIds: Uint32Array;
  readonly styleDict: Uint32Array;
  /** Indices of the conditional-format rules that reach the window, in rule order. */
  readonly condActive: Uint32Array;
  /**
   * Each cell's conditional matches, `ceil(condActive.length / 32)` words per
   * cell: bit `i` of word `w` means rule `condActive[w * 32 + i]` holds.
   * Empty when no rule reaches the window.
   */
  readonly condMatches: Uint32Array;
  readonly localStringCount: number;
}

/** Resolved values of one rectangle plus its style dictionary, row-major. */
export interface RectangleSnapshot {
  /** Resolved scalar per cell; `null` for empty cells. */
  readonly values: readonly CellScalar[];
  /** Style dictionary slot per cell; index into {@link styles}. */
  readonly styleIds: Uint32Array;
  /** Style dictionary shared by every cell of the rectangle. */
  readonly styles: readonly CellStyle[];
}

/** Validates the internal packed layout before exposing zero-copy owned-buffer views. */
export function decodePackedWindow(packed: Uint8Array): DecodedPackedWindow {
  if (packed.byteLength < WINDOW_PACKED_HEADER_BYTES) {
    throw new Error("Sheetwrite: truncated packed window");
  }

  const header = new DataView(packed.buffer, packed.byteOffset, WINDOW_PACKED_HEADER_BYTES);
  const magic = header.getUint32(0, true);
  const version = header.getUint32(4, true);
  const header_bytes = header.getUint32(8, true);
  const total_bytes = header.getUint32(12, true);
  const n_rows = header.getUint32(16, true);
  const n_cols = header.getUint32(20, true);
  const cell_count = header.getUint32(24, true);
  const style_count = header.getUint32(28, true);
  const cond_count = header.getUint32(32, true);
  const local_string_count = header.getUint32(36, true);

  if (
    magic !== WINDOW_PACKED_MAGIC ||
    version !== WINDOW_PACKED_VERSION ||
    header_bytes !== WINDOW_PACKED_HEADER_BYTES
  ) {
    throw new Error("Sheetwrite: invalid packed window header");
  }

  if (total_bytes > packed.byteLength) {
    throw new Error("Sheetwrite: truncated packed window");
  }

  if (total_bytes !== packed.byteLength) {
    throw new Error("Sheetwrite: invalid packed window length");
  }

  const expected_cell_count = n_rows * n_cols;
  if (!Number.isSafeInteger(expected_cell_count) || expected_cell_count !== cell_count) {
    throw new Error("Sheetwrite: invalid packed window dimensions");
  }

  const kinds_start = WINDOW_PACKED_HEADER_BYTES;
  const numbers_start = align_to8(checked_packed_end(kinds_start, cell_count));
  const string_ids_start = checked_packed_end(
    numbers_start,
    cell_count * Float64Array.BYTES_PER_ELEMENT,
  );
  const string_index_start = checked_packed_end(
    string_ids_start,
    cell_count * Uint32Array.BYTES_PER_ELEMENT,
  );
  const style_ids_start = checked_packed_end(
    string_index_start,
    cell_count * Int32Array.BYTES_PER_ELEMENT,
  );
  const style_dict_start = checked_packed_end(
    style_ids_start,
    cell_count * Uint32Array.BYTES_PER_ELEMENT,
  );
  const cond_section_start = checked_packed_end(
    style_dict_start,
    style_count * Uint32Array.BYTES_PER_ELEMENT,
  );
  const expected_bytes = checked_packed_end(
    cond_section_start,
    cond_count * Uint32Array.BYTES_PER_ELEMENT,
  );

  if (expected_bytes !== total_bytes) {
    throw new Error("Sheetwrite: invalid packed window layout");
  }

  const base = packed.byteOffset;
  if (
    (base + numbers_start) % Float64Array.BYTES_PER_ELEMENT !== 0 ||
    (base + string_ids_start) % Uint32Array.BYTES_PER_ELEMENT !== 0
  ) {
    throw new Error("Sheetwrite: invalid packed window alignment");
  }

  const cond_section = new Uint32Array(packed.buffer, base + cond_section_start, cond_count);
  const active_count = cond_section[0] ?? 0;
  const words = Math.ceil(active_count / 32);
  if (
    cond_count !== 0 &&
    (active_count === 0 || cond_count !== 1 + active_count + cell_count * words)
  ) {
    throw new Error("Sheetwrite: invalid packed conditional-match length");
  }

  return {
    nRows: n_rows,
    nCols: n_cols,
    kinds: new Uint8Array(packed.buffer, base + kinds_start, cell_count),
    numbers: new Float64Array(packed.buffer, base + numbers_start, cell_count),
    stringIds: new Uint32Array(packed.buffer, base + string_ids_start, cell_count),
    stringIndex: new Int32Array(packed.buffer, base + string_index_start, cell_count),
    styleIds: new Uint32Array(packed.buffer, base + style_ids_start, cell_count),
    styleDict: new Uint32Array(packed.buffer, base + style_dict_start, style_count),
    condActive: cond_section.subarray(1, 1 + active_count),
    condMatches: cond_section.subarray(1 + active_count),
    localStringCount: local_string_count,
  };
}

function checked_packed_end(start: number, byte_length: number): number {
  const end = start + byte_length;
  if (!Number.isSafeInteger(end) || start < 0 || byte_length < 0) {
    throw new Error("Sheetwrite: invalid packed window layout");
  }
  return end;
}

function align_to8(value: number): number {
  return Math.ceil(value / Float64Array.BYTES_PER_ELEMENT) * Float64Array.BYTES_PER_ELEMENT;
}

export interface PersistedCellView {
  readonly coordinates: Uint32Array;
  readonly values: readonly CellScalar[];
  readonly styles: readonly CellStyle[];
  readonly formulaOffsets: Uint32Array;
  readonly formulaSources: readonly string[];
  readonly referenceOffsets: Uint32Array;
  readonly referenceTargets: Uint32Array;
  /** The typed error constant of each cell that holds one, by its offset. */
  readonly errors: ReadonlyMap<number, CellErrorCode>;
}

/** Exact internal diagnostics attached to each decoded visible-window read. */
interface VisibleWindowResourceMetrics {
  readonly ffiCalls: number;
  readonly ffiBoundaryCalls: number;
  readonly ffiInputBytes: number;
  readonly ffiOutputBytes: number;
  readonly ffiLargestTransferBytes: number;
  /** Fresh JS-owned packed-buffer allocation plus an optional local-string array. */
  readonly ffiOutputAllocationEvents: number;
}

export type InstrumentedVisibleWindowView = VisibleWindowView & VisibleWindowResourceMetrics;

/** Owns packed-window decoding, caches, and reusable viewport scratch. */
export class StoreWindowReader {
  private readonly cols_u32_cache = new WeakMap<ReadonlyArray<number>, Uint32Array>();
  private values_scratch: CellScalar[] = [];
  private readonly string_cache = new Map<number, string>();
  private string_pool_epoch: number | undefined;
  private visible_string_pool_epoch: number | undefined;
  private readonly cond_rules_synced = new Map<SheetId, string>();
  private conditional_rule_input_bytes = 0;
  private conditional_rule_largest_input_bytes = 0;
  /**
   * A rule a dialog previews before it commits it: first in its sheet's
   * list, so the new rule's top priority, and in the signature with the
   * rest, so a change re-sends the rules. Null when no dialog previews one.
   */
  private preview_rule: ConditionalFormatRule | null = null;

  constructor(
    private wasm: CellStore,
    private readonly sheets: SheetRegistry,
    private readonly styles: StyleDictionary,
  ) {
    // Colour scales, data bars, icon sets and the formula rules' formulas
    // start loading with the document, so they usually arrive before the
    // first paint.
    for (const sheet of sheets.workbook.sheets) preloadConditionalModules(sheet.conditionalFormats);
  }

  replaceEngine(wasm: CellStore): void {
    this.clear();
    this.wasm = wasm;
  }

  spillDerivedMask(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
  ): Uint8Array {
    return this.wasm.spillDerivedMask(
      this.sheets.handleOf(sheet),
      rows.start,
      rows.end,
      this.cols_u32_for(cols),
    );
  }

  captureSourcesForRows(
    sheet: SheetId,
    rows: Uint32Array,
    cols: readonly number[],
  ): SourceSnapshot | undefined {
    if (rows.length === 0 || cols.length === 0) return undefined;
    return this.wasm.captureSourcesForRows(
      this.sheets.handleOf(sheet),
      rows,
      this.cols_u32_for(cols),
    );
  }

  capturePersistedCells(sheet: SheetId): PersistedCellView {
    const string_pool_epoch = this.wasm.stringPoolEpoch();
    const packed = this.wasm.persistedCellData(this.sheets.handleOf(sheet));
    const coordinates: number[] = [];
    const values: CellScalar[] = [];
    const styles: CellStyle[] = [];
    const formula_offsets: number[] = [];
    const formula_sources: string[] = [];
    const reference_offsets: number[] = [];
    const reference_targets: number[] = [];
    // Each distinct pool string crosses from WASM once; text cells repeat a few strings.
    const string_ids: number[] = [];
    const string_slots = new Map<number, number>();
    const string_offsets: number[] = [];
    const string_cells: number[] = [];
    // Every formula's UTF-8 is decoded in one call, then cut by its UTF-16 length.
    let source_bytes: Uint8Array = new Uint8Array(INITIAL_SOURCE_BYTES);
    let source_used = 0;
    const source_units: number[] = [];
    const errors = new Map<number, CellErrorCode>();
    let cursor = 0;

    while (cursor < packed.length) {
      if (packed.length - cursor < 8) {
        throw new Error("Sheetwrite: truncated persisted-cell projection");
      }

      const row = packed[cursor++]!;
      const col = packed[cursor++]!;
      const kind = packed[cursor++]!;
      const number = packed[cursor++]!;
      const style_id = packed[cursor++]!;
      const string_id = packed[cursor++]!;
      const source_kind = packed[cursor++]!;
      const source_length = packed[cursor++]!;

      if (
        !Number.isSafeInteger(row) ||
        row < 0 ||
        !Number.isSafeInteger(col) ||
        col < 0 ||
        !Number.isSafeInteger(kind) ||
        kind < 0 ||
        !Number.isSafeInteger(style_id) ||
        style_id < 0 ||
        !Number.isSafeInteger(source_kind) ||
        !Number.isSafeInteger(source_length) ||
        source_length < 0
      ) {
        throw new Error("Sheetwrite: invalid persisted-cell projection");
      }

      const offset = values.length;
      coordinates.push(row, col);
      values.push(kind === KIND_NUMBER ? number : kind === KIND_BOOL ? number !== 0 : null);
      if (kind === KIND_ERROR) {
        const error = cellErrorCode(ERROR_SENTINELS[number] ?? "");
        if (error === null) throw new Error("Sheetwrite: invalid persisted error constant");
        values[offset] = error;
        errors.set(offset, error);
      }
      styles.push(this.styles.get(style_id));

      if (kind === KIND_STRING && string_id >= 0) {
        if (!Number.isSafeInteger(string_id)) {
          throw new Error("Sheetwrite: invalid persisted string id");
        }

        let slot = string_slots.get(string_id);
        if (slot === undefined) {
          slot = string_ids.length;
          string_slots.set(string_id, slot);
          string_ids.push(string_id);
        }
        string_offsets.push(offset);
        string_cells.push(slot);
      }

      if (source_kind === PERSISTED_SOURCE_FORMULA) {
        const word_count = Math.ceil(source_length / 4);
        if (cursor + word_count > packed.length) {
          throw new Error("Sheetwrite: truncated persisted formula source");
        }

        source_bytes = with_capacity(source_bytes, source_used + source_length);
        let units = 0;
        for (let word_index = 0; word_index < word_count; word_index++) {
          const word = packed[cursor++]!;
          if (!Number.isSafeInteger(word) || word < 0 || word > 0xffff_ffff) {
            throw new Error("Sheetwrite: invalid persisted formula source");
          }

          const word_bytes = Math.min(4, source_length - word_index * 4);
          for (let byte = 0; byte < word_bytes; byte++) {
            const value = (word >>> (byte * 8)) & 0xff;
            source_bytes[source_used++] = value;
            // A lead byte starts a character: four-byte ones take a surrogate pair.
            if ((value & 0xc0) !== 0x80) units += value >= 0xf0 ? 2 : 1;
          }
        }

        formula_offsets.push(offset);
        source_units.push(units);
      } else if (source_kind === PERSISTED_SOURCE_REFERENCE) {
        if (source_length !== 3 || cursor + 3 > packed.length) {
          throw new Error("Sheetwrite: invalid persisted reference source");
        }

        const target_sheet = packed[cursor++]!;
        const target_row = packed[cursor++]!;
        const target_col = packed[cursor++]!;
        if (
          !Number.isSafeInteger(target_sheet) ||
          target_sheet < 0 ||
          !Number.isSafeInteger(target_row) ||
          target_row < 0 ||
          !Number.isSafeInteger(target_col) ||
          target_col < 0
        ) {
          throw new Error("Sheetwrite: invalid persisted reference target");
        }

        reference_offsets.push(offset);
        reference_targets.push(target_sheet, target_row, target_col);
      } else if (source_kind !== PERSISTED_SOURCE_NONE || source_length !== 0) {
        throw new Error("Sheetwrite: invalid persisted source kind");
      }
    }

    const joined_sources = UTF8_DECODER.decode(source_bytes.subarray(0, source_used));
    let source_start = 0;
    for (const units of source_units) {
      formula_sources.push(joined_sources.slice(source_start, source_start + units));
      source_start += units;
    }
    if (source_start !== joined_sources.length) {
      throw new Error("Sheetwrite: invalid persisted formula source");
    }

    this.sync_string_pool_epoch(string_pool_epoch);
    if (string_ids.length > 0) {
      const texts = this.wasm.poolStrings(Uint32Array.from(string_ids));
      if (texts.length !== string_ids.length) {
        throw new Error("Sheetwrite: invalid persisted string projection");
      }

      for (let index = 0; index < string_offsets.length; index++) {
        values[string_offsets[index]!] = texts[string_cells[index]!] ?? null;
      }
    }

    return {
      coordinates: Uint32Array.from(coordinates),
      values,
      styles,
      formulaOffsets: Uint32Array.from(formula_offsets),
      formulaSources: formula_sources,
      referenceOffsets: Uint32Array.from(reference_offsets),
      referenceTargets: Uint32Array.from(reference_targets),
      errors,
    };
  }

  read(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
    order: Uint32Array | undefined,
    applyConditionalRules: boolean,
  ): InstrumentedVisibleWindowView {
    const handle = this.sheets.handleOf(sheet);
    const is_paged = this.wasm.isPaged(handle);

    try {
      return this.read_pinned(sheet, rows, cols, order, applyConditionalRules, is_paged);
    } finally {
      if (is_paged) {
        this.wasm.pinReadWindow(handle, 0, 0, EMPTY_PIN_COLUMNS, EMPTY_PIN_COLUMNS);
      }
    }
  }

  private read_pinned(
    sheet: SheetId,
    rows: { start: number; end: number },
    cols: readonly number[],
    order: Uint32Array | undefined,
    apply_conditional_rules: boolean,
    is_paged: boolean,
  ): InstrumentedVisibleWindowView {
    const handle = this.sheets.handleOf(sheet);
    const cols_u32 = this.cols_u32_for(cols);
    const data_rows = order?.subarray(rows.start, Math.min(rows.end, order.length));
    let ffi_calls = 1;
    let ffi_input_bytes = cols_u32.byteLength;
    let ffi_largest_transfer_bytes = cols_u32.byteLength;

    if (is_paged) {
      this.wasm.pinReadWindow(
        handle,
        data_rows ? 0 : rows.start,
        data_rows ? 0 : rows.end,
        data_rows ?? EMPTY_PIN_COLUMNS,
        cols_u32,
      );
      ffi_calls += 2;
      ffi_input_bytes += cols_u32.byteLength;
      ffi_input_bytes += data_rows?.byteLength ?? 0;
      ffi_largest_transfer_bytes = Math.max(ffi_largest_transfer_bytes, data_rows?.byteLength ?? 0);
    }

    const conditional_sync = apply_conditional_rules
      ? this.sync_conditional_rules(sheet, handle)
      : 0;
    const has_cond_rules = (conditional_sync & CONDITIONAL_HAS_RULES) !== 0;
    const has_scales = (conditional_sync & CONDITIONAL_HAS_SCALES) !== 0;

    if ((conditional_sync & CONDITIONAL_RULES_UPDATED) !== 0) {
      ffi_calls += 1;
      ffi_input_bytes += this.conditional_rule_input_bytes;
      ffi_largest_transfer_bytes = Math.max(
        ffi_largest_transfer_bytes,
        this.conditional_rule_largest_input_bytes,
      );
    }

    let view: WindowView;
    let expected_rows: number;

    if (data_rows) {
      expected_rows = data_rows.length;
      ffi_input_bytes += data_rows.byteLength;
      ffi_largest_transfer_bytes = Math.max(ffi_largest_transfer_bytes, data_rows.byteLength);
      view = this.wasm.getWindowRows(handle, data_rows, cols_u32);
    } else {
      expected_rows = Math.max(0, rows.end - rows.start);
      view = this.wasm.getWindow(handle, rows.start, rows.end, cols_u32);
    }

    ffi_calls += 1;

    let packed: Uint8Array;
    let decoded: DecodedPackedWindow;
    let strings: string[];
    let string_pool_epoch: number;
    let conditional_values: Float64Array = EMPTY_CONDITIONAL_VALUES;

    try {
      string_pool_epoch = view.stringPoolEpoch();
      packed = view.takePacked();
      decoded = decodePackedWindow(packed);

      if (
        decoded.nCols !== cols_u32.length ||
        decoded.nRows > expected_rows ||
        (order !== undefined && decoded.nRows !== expected_rows)
      ) {
        throw new Error("Sheetwrite: invalid packed window shape");
      }

      if (has_scales && decoded.condActive.length > 0) {
        conditional_values = view.takeConditionalValues();
        ffi_calls += 1;
      }

      strings = decoded.localStringCount === 0 ? [] : view.takeStrings();
      if (strings.length !== decoded.localStringCount) {
        throw new Error("Sheetwrite: invalid packed window strings");
      }

      for (let index = 0; index < decoded.kinds.length; index++) {
        const kind = decoded.kinds[index];
        const local = decoded.stringIndex[index]!;
        const pool = decoded.stringIds[index]!;

        if (
          (kind !== KIND_EMPTY &&
            kind !== KIND_NUMBER &&
            kind !== KIND_STRING &&
            kind !== KIND_BOOL &&
            kind !== KIND_ERROR) ||
          local < -1 ||
          local >= strings.length ||
          (local >= 0 && ((kind !== KIND_STRING && kind !== KIND_ERROR) || pool !== NO_STRING)) ||
          (kind === KIND_STRING && pool === NO_STRING && local < 0) ||
          (kind === KIND_ERROR && local < 0)
        ) {
          throw new Error("Sheetwrite: invalid packed window value");
        }
      }
    } finally {
      view.free();
    }

    const {
      kinds,
      numbers,
      stringIds: string_ids,
      stringIndex: string_index,
      styleIds: style_ids,
      styleDict: style_dict,
    } = decoded;
    this.sync_string_pool_epoch(string_pool_epoch);

    // Rectangle and history reads also fill the string cache, but the worker
    // never gets those strings. When the epoch differs from the last visible
    // read's, clear the cache so this read sends every string it uses.
    if (this.visible_string_pool_epoch !== string_pool_epoch) {
      this.string_cache.clear();
      this.visible_string_pool_epoch = string_pool_epoch;
    }

    const string_output_allocation_events = decoded.localStringCount === 0 ? 0 : 1;
    let ffi_boundary_calls = ffi_calls + 3 + string_output_allocation_events;
    let local_string_bytes = 0;
    for (const value of strings) local_string_bytes += utf8ByteLength(value);

    let ffi_output_bytes = packed.byteLength + local_string_bytes + conditional_values.byteLength;
    const ffi_output_allocation_events = 1 + string_output_allocation_events;
    ffi_largest_transfer_bytes = Math.max(
      ffi_largest_transfer_bytes,
      packed.byteLength,
      local_string_bytes,
    );

    let string_pool_update_ids: Uint32Array | undefined;
    let string_pool_update_values: string[] | undefined;
    let missing_id_set: Set<number> | null = null;
    if (this.string_cache.size >= STRING_CACHE_CAP) this.string_cache.clear();

    for (let i = 0; i < string_ids.length; i++) {
      const id = string_ids[i];
      if (id !== undefined && id !== NO_STRING && !this.string_cache.has(id)) {
        if (!missing_id_set) missing_id_set = new Set<number>();
        missing_id_set.add(id);
      }
    }

    if (missing_id_set) {
      string_pool_update_ids = Uint32Array.from(missing_id_set);
      string_pool_update_values = this.wasm.poolStrings(string_pool_update_ids);
      ffi_calls += 1;
      ffi_boundary_calls += 1;
      ffi_input_bytes += string_pool_update_ids.byteLength;
      let pool_string_bytes = 0;
      for (const value of string_pool_update_values) pool_string_bytes += utf8ByteLength(value);

      ffi_output_bytes += pool_string_bytes;
      ffi_largest_transfer_bytes = Math.max(
        ffi_largest_transfer_bytes,
        string_pool_update_ids.byteLength,
        pool_string_bytes,
      );

      for (let i = 0; i < string_pool_update_values.length; i++) {
        this.string_cache.set(
          string_pool_update_ids[i] ?? NO_STRING,
          string_pool_update_values[i] ?? "",
        );
      }
    }

    const values = this.values_for(kinds.length);

    for (let i = 0; i < kinds.length; i++) {
      if (kinds[i] === KIND_NUMBER) {
        values[i] = numbers[i] ?? null;
      } else if (kinds[i] === KIND_BOOL) {
        values[i] = (numbers[i] ?? 0) !== 0;
      } else if (kinds[i] === KIND_STRING) {
        const pool_id = string_ids[i] ?? NO_STRING;

        if (pool_id !== NO_STRING) {
          values[i] = this.string_cache.get(pool_id) ?? null;
        } else {
          const string_slot = string_index[i] ?? -1;
          values[i] = string_slot >= 0 ? (strings[string_slot] ?? null) : null;
        }
      } else if (kinds[i] === KIND_ERROR) {
        // A typed error constant: its sentinel, as a formula's error.
        values[i] = strings[string_index[i] ?? -1] ?? null;
      } else {
        values[i] = null;
      }
    }

    const window_styles = this.styles_from(style_dict);
    const overlay = { rows, cols, order, styleIds: style_ids, styles: window_styles };
    this.merge_hyperlink_styles(overlay, sheet);
    this.merge_pivot_formats(overlay, sheet);

    if (has_cond_rules && decoded.condMatches.length > 0) {
      this.merge_cond_matches(sheet, decoded, conditional_values, window_styles);
    }

    return {
      sheet,
      rows: { start: rows.start, end: rows.end },
      cols,
      values,
      styleIds: style_ids,
      styles: window_styles,
      valueKinds: kinds,
      numberValues: numbers,
      stringPoolEpoch: string_pool_epoch,
      stringPoolIds: string_ids,
      stringLocalIds: string_index,
      stringPoolUpdateIds: string_pool_update_ids,
      stringPoolUpdateValues: string_pool_update_values,
      localStrings: strings,
      ffiInputBytes: ffi_input_bytes,
      ffiOutputBytes: ffi_output_bytes,
      ffiLargestTransferBytes: ffi_largest_transfer_bytes,
      ffiBoundaryCalls: ffi_boundary_calls,
      ffiOutputAllocationEvents: ffi_output_allocation_events,
      ffiCalls: ffi_calls,
    };
  }

  conditionalRulesChanged(sheet: SheetId): void {
    this.cond_rules_synced.delete(sheet);
    this.sync_conditional_rules(sheet, this.sheets.handleOf(sheet));
  }

  /** Paint `rule` over its sheet as though it came first, until null clears it. */
  setConditionalPreview(rule: ConditionalFormatRule | null): void {
    const previous = this.preview_rule;
    this.preview_rule = rule;
    preloadConditionalModules(rule === null ? undefined : [rule]);
    if (previous !== null) this.conditionalRulesChanged(previous.range.sheet);
    if (rule !== null && rule.range.sheet !== previous?.range.sheet) {
      this.conditionalRulesChanged(rule.range.sheet);
    }
  }

  /** `sheet`'s rules, the previewed one first. */
  private rules_of(sheet: SheetId): readonly ConditionalFormatRule[] {
    const rules = this.sheets.sheetMeta(sheet).conditionalFormats ?? [];
    const preview = this.preview_rule;
    return preview === null || preview.range.sheet !== sheet ? rules : [preview, ...rules];
  }

  /**
   * Previous values and styles of one rectangle, row-major, in one packed read.
   *
   * Change capture uses this read for a rectangle, not one `getCell` per
   * cell. It is not a viewport read — it never pins paged rows and never merges
   * hyperlink or conditional styles — so every entry is exactly what `getCell`
   * returns for the same cell.
   */
  readRectangle(
    sheet: SheetId,
    startRow: number,
    rows: number,
    cols: readonly number[],
  ): RectangleSnapshot {
    const view = this.wasm.getWindow(
      this.sheets.handleOf(sheet),
      startRow,
      startRow + rows,
      this.cols_u32_for(cols),
    );
    let decoded: DecodedPackedWindow;
    let strings: string[];
    let string_pool_epoch: number;
    try {
      string_pool_epoch = view.stringPoolEpoch();
      decoded = decodePackedWindow(view.takePacked());
      if (decoded.nCols !== cols.length || decoded.nRows !== rows) {
        throw new Error("Sheetwrite: invalid packed window shape");
      }

      strings = decoded.localStringCount === 0 ? [] : view.takeStrings();
      if (strings.length !== decoded.localStringCount) {
        throw new Error("Sheetwrite: invalid packed window strings");
      }

      for (let index = 0; index < decoded.kinds.length; index++) {
        const kind = decoded.kinds[index];
        const local = decoded.stringIndex[index] ?? -1;
        const pool = decoded.stringIds[index] ?? NO_STRING;
        if (
          (kind !== KIND_EMPTY &&
            kind !== KIND_NUMBER &&
            kind !== KIND_STRING &&
            kind !== KIND_BOOL &&
            kind !== KIND_ERROR) ||
          local < -1 ||
          local >= strings.length ||
          (local >= 0 && ((kind !== KIND_STRING && kind !== KIND_ERROR) || pool !== NO_STRING)) ||
          (kind === KIND_STRING && pool === NO_STRING && local < 0) ||
          (kind === KIND_ERROR && local < 0)
        ) {
          throw new Error("Sheetwrite: invalid packed window value");
        }
      }
    } finally {
      view.free();
    }

    const {
      kinds,
      numbers,
      stringIds: string_ids,
      stringIndex: string_index,
      styleIds: style_ids,
      styleDict: style_dict,
    } = decoded;
    this.sync_string_pool_epoch(string_pool_epoch);
    if (this.string_cache.size >= STRING_CACHE_CAP) this.string_cache.clear();
    let missing_id_set: Set<number> | null = null;
    for (let index = 0; index < string_ids.length; index++) {
      const id = string_ids[index];
      if (id !== undefined && id !== NO_STRING && !this.string_cache.has(id)) {
        if (!missing_id_set) missing_id_set = new Set<number>();
        missing_id_set.add(id);
      }
    }

    if (missing_id_set) {
      const missing_ids = Uint32Array.from(missing_id_set);
      const resolved = this.wasm.poolStrings(missing_ids);
      for (let index = 0; index < resolved.length; index++) {
        this.string_cache.set(missing_ids[index] ?? NO_STRING, resolved[index] ?? "");
      }
    }

    const values = new Array<CellScalar>(kinds.length);
    for (let index = 0; index < kinds.length; index++) {
      const kind = kinds[index];
      if (kind === KIND_NUMBER) {
        values[index] = numbers[index] ?? null;
      } else if (kind === KIND_BOOL) {
        values[index] = (numbers[index] ?? 0) !== 0;
      } else if (kind === KIND_STRING) {
        const pool_id = string_ids[index] ?? NO_STRING;
        values[index] =
          pool_id !== NO_STRING
            ? (this.string_cache.get(pool_id) ?? null)
            : (strings[string_index[index] ?? -1] ?? null);
      } else if (kind === KIND_ERROR) {
        values[index] = strings[string_index[index] ?? -1] ?? null;
      } else {
        values[index] = null;
      }
    }

    return { values, styleIds: style_ids, styles: this.styles_from(style_dict) };
  }

  resourceOwners(): ResourceOwnerBytes[] {
    let cached_string_bytes = 0;
    for (const value of this.string_cache.values()) cached_string_bytes += value.length * 2;
    let conditional_signature_bytes = 0;
    for (const value of this.cond_rules_synced.values())
      conditional_signature_bytes += value.length * 2;
    return [
      {
        owner: "js.window.values-scratch",
        logicalBytes: 0,
        allocatedBytes: 0,
        entries: this.values_scratch.length,
        measurement: "entry-count-only",
      },
      {
        owner: "js.window.string-cache",
        logicalBytes: cached_string_bytes,
        allocatedBytes: cached_string_bytes,
        entries: this.string_cache.size,
        measurement: "utf16-upper-bound",
      },
      {
        owner: "js.window.conditional-signatures",
        logicalBytes: conditional_signature_bytes,
        allocatedBytes: conditional_signature_bytes,
        entries: this.cond_rules_synced.size,
        measurement: "utf16-upper-bound",
      },
    ];
  }

  clear(): void {
    this.values_scratch = [];
    this.string_cache.clear();
    this.string_pool_epoch = undefined;
    this.visible_string_pool_epoch = undefined;
    this.cond_rules_synced.clear();
  }

  /**
   * Drop the decoded pool strings and the value scratch. The next read decodes
   * its strings again and lists all of them as pool updates, so a worker that
   * dropped its own string cache gets every string it paints.
   */
  trim(): void {
    this.values_scratch = [];
    this.string_cache.clear();
  }

  removeSheet(sheet: SheetId): void {
    this.cond_rules_synced.delete(sheet);
  }

  private sync_string_pool_epoch(epoch: number): void {
    if (epoch !== this.string_pool_epoch) {
      this.string_cache.clear();
      this.string_pool_epoch = epoch;
    }
  }

  private cols_u32_for(cols: readonly number[]): Uint32Array {
    const cached = this.cols_u32_cache.get(cols);
    if (cached && cached.length === cols.length) {
      let same_columns = true;
      for (let i = 0; i < cols.length; i++) {
        if (cached[i] !== cols[i]) {
          same_columns = false;
          break;
        }
      }
      if (same_columns) return cached;
    }

    const fresh = Uint32Array.from(cols);
    this.cols_u32_cache.set(cols, fresh);
    return fresh;
  }

  private values_for(cell_count: number): CellScalar[] {
    if (this.values_scratch.length !== cell_count) {
      this.values_scratch = new Array<CellScalar>(cell_count);
    }
    const values = this.values_scratch;
    if (cell_count > WINDOW_SCRATCH_MAX_REUSE) {
      this.values_scratch = [];
    }
    return values;
  }

  private styles_from(style_dict: Uint32Array): CellStyle[] {
    const styles: CellStyle[] = new Array(style_dict.length);
    for (let index = 0; index < style_dict.length; index++) {
      styles[index] = this.styles.get(style_dict[index]!);
    }
    return styles;
  }

  private sync_conditional_rules(sheet: SheetId, handle: number): number {
    const rules = this.rules_of(sheet);
    const packable = rules
      .filter((rule) => rule.range.sheet === sheet)
      .slice(0, MAX_CONDITIONAL_FORMAT_RULES);
    // Rules wait for the code they need: until it loads a scale or a formula
    // rule is sent as one that holds nowhere, and the arrival resends them.
    const painter = conditionalPaint.loaded;
    const present =
      (packable.length > 0 ? CONDITIONAL_HAS_RULES : 0) |
      (painter && packable.some((rule) => isVisualPredicate(rule.when))
        ? CONDITIONAL_HAS_SCALES
        : 0);
    const loaded = `${conditionalFormulas.loaded ? 1 : 0}${painter ? 1 : 0}`;
    const signature = `${loaded}${conditional_rules_signature(packable)}`;
    if (this.cond_rules_synced.get(sheet) === signature) {
      this.conditional_rule_input_bytes = 0;
      this.conditional_rule_largest_input_bytes = 0;
      return present;
    }

    this.cond_rules_synced.set(sheet, signature);

    const kinds = new Uint8Array(packable.length);
    const bounds = new Uint32Array(packable.length * 4);
    const nums = new Float64Array(packable.length);
    const strs: string[] = new Array(packable.length).fill("");
    const flags = new Uint8Array(packable.length);
    const thresholds: number[] = [];
    const threshold_formulas: string[] = [];
    // Per rule: its area count, then each area; 0 for a rule over `range` alone.
    const areas: number[] = [];

    for (let i = 0; i < packable.length; i++) {
      const rule = packable[i]!;
      // Formulas are written for the first area's top-left; the engine
      // gets the bounding box of every area.
      const first = normalized_bounds(rule.range);
      let [r0, c0, r1, c1] = first;
      if (rule.ranges && rule.ranges.length > 0) {
        areas.push(rule.ranges.length + 1, r0, c0, r1, c1);
        for (const range of rule.ranges) {
          const area = normalized_bounds(range);
          areas.push(...area);
          r0 = Math.min(r0, area[0]);
          c0 = Math.min(c0, area[1]);
          r1 = Math.max(r1, area[2]);
          c1 = Math.max(c1, area[3]);
        }
      } else {
        areas.push(0);
      }
      bounds[i * 4] = r0;
      bounds[i * 4 + 1] = c0;
      bounds[i * 4 + 2] = r1;
      bounds[i * 4 + 3] = c1;
      const when = rule.when;
      if (when.kind === "greaterThan") {
        kinds[i] = CONDITIONAL_GREATER_THAN;
        nums[i] = when.value;
      } else if (when.kind === "lessThan") {
        kinds[i] = CONDITIONAL_LESS_THAN;
        nums[i] = when.value;
      } else if (when.kind === "equal") {
        if (typeof when.value === "number") {
          kinds[i] = CONDITIONAL_EQUAL_NUMBER;
          nums[i] = when.value;
        } else if (typeof when.value === "string") {
          kinds[i] = CONDITIONAL_EQUAL_STRING;
          strs[i] = when.value;
        } else {
          kinds[i] = CONDITIONAL_EQUAL_EMPTY;
        }
      } else if (when.kind === "contains") {
        kinds[i] = CONDITIONAL_CONTAINS;
        strs[i] = when.text;
        flags[i] = when.matchCase ? CONDITIONAL_MATCH_CASE : 0;
      } else if (when.kind === "formula") {
        kinds[i] = CONDITIONAL_FORMULA;
        strs[i] = when.source;
      } else if (isFormulaPredicate(when)) {
        const formulas = conditionalFormulas.loaded;
        if (!formulas) requestPaintModule(conditionalFormulas);
        kinds[i] = CONDITIONAL_FORMULA;
        strs[i] = formulas?.predicateFormula(when, first[0], first[1]) ?? NEVER_HOLDS;
      } else if (when.kind === "top") {
        kinds[i] = CONDITIONAL_TOP;
        nums[i] = when.rank;
        flags[i] = (when.percent ? CONDITIONAL_PERCENT : 0) | (when.bottom ? CONDITIONAL_LOW : 0);
      } else if (when.kind === "average") {
        kinds[i] = CONDITIONAL_AVERAGE;
        nums[i] = when.stdDev ?? 0;
        flags[i] = (when.below ? CONDITIONAL_LOW : 0) | (when.orEqual ? CONDITIONAL_OR_EQUAL : 0);
      } else if (when.kind === "duplicates" || when.kind === "unique") {
        kinds[i] = CONDITIONAL_DUPLICATES;
        flags[i] = when.kind === "unique" ? CONDITIONAL_UNIQUE : 0;
      } else if (painter) {
        kinds[i] = CONDITIONAL_SCALE;
        painter.encodeThresholds(when, thresholds, threshold_formulas);
      } else {
        requestPaintModule(conditionalPaint);
        kinds[i] = CONDITIONAL_FORMULA;
        strs[i] = NEVER_HOLDS;
      }

      if (rule.stopIfTrue) flags[i] = (flags[i] ?? 0) | CONDITIONAL_STOP_IF_TRUE;
    }

    const threshold_values = Float64Array.from(thresholds);
    const string_bytes = [...strs, ...threshold_formulas].reduce(
      (bytes, value) => bytes + utf8ByteLength(value),
      0,
    );
    const area_values = Uint32Array.from(areas);
    this.conditional_rule_input_bytes =
      kinds.byteLength +
      bounds.byteLength +
      nums.byteLength +
      flags.byteLength +
      threshold_values.byteLength +
      area_values.byteLength +
      string_bytes;
    this.conditional_rule_largest_input_bytes = Math.max(
      kinds.byteLength,
      bounds.byteLength,
      nums.byteLength,
      flags.byteLength,
      threshold_values.byteLength,
      area_values.byteLength,
      string_bytes,
    );
    this.wasm.setConditionalRules(
      handle,
      kinds,
      bounds,
      nums,
      strs,
      flags,
      threshold_values,
      threshold_formulas,
      area_values,
    );
    return present | CONDITIONAL_RULES_UPDATED;
  }

  /**
   * Number formats over the pivots of `sheet`. Each value field's format
   * covers its value cells, as Excel applies Value Field Settings › Number
   * Format; value fields repeat across each column group, so a data column's
   * field is its offset modulo the number of value fields. Each row and
   * column field's source format covers its labels, as Excel shows them.
   */
  private merge_pivot_formats(window: StyleOverlayWindow, sheet: SheetId): void {
    const pivots = this.sheets.sheetMeta(sheet).pivots ?? [];
    if (pivots.length === 0) return;

    const status = this.wasm.pivotStatus(this.sheets.handleOf(sheet));
    const merged = new Map<string, number>();
    const with_format = (base: CellStyle | undefined, number_format: string): CellStyle => ({
      ...base,
      numberFormat: number_format,
    });
    pivots.forEach((pivot, index) => {
      const record = pivotStatusAt(status, index);
      if (!record || record.error !== 0 || record.rows === 0) return;
      const last = [record.row + record.rows - 1, record.col + record.cols - 1] as const;
      const shown = window_data_rows(window, record.row, last[0]);
      if (shown === null) return;

      const formats = pivot.values.map(pivotValueNumberFormat);
      const first_col = record.col + record.labelCols;
      if (formats.some(Boolean)) {
        overlay_rect(
          window,
          merged,
          [record.row + record.headerRows, first_col],
          last,
          (_row, col) => formats[(col - first_col) % formats.length],
          with_format,
        );
      }

      const output_rows = { start: shown.first - record.row, end: shown.last - record.row + 1 };
      const label_at = this.pivotLabelFormats(sheet, index, pivot, record, output_rows);
      if (label_at === null) return;
      overlay_rect(
        window,
        merged,
        [record.row, record.col],
        last,
        (row, col) => label_at(row - record.row, col - record.col),
        with_format,
      );
    });
  }

  /**
   * The number format of each label of pivot `index` on `sheet`, by output
   * row and column, in output rows `rows`; null when every row and column
   * field of `pivot` is General. One engine call reads the row depths of
   * those rows when compact rows share their label column.
   */
  pivotLabelFormats(
    sheet: SheetId,
    index: number,
    pivot: PivotDefinition,
    layout: PivotLabelLayout,
    rows: { start: number; end: number },
  ): ((row: number, col: number) => string | undefined) | null {
    const formats = this.axisFormatsOf(pivot);
    if (formats === null) return null;

    const first = Math.max(0, rows.start - layout.headerRows);
    const depths = pivotNeedsRowDepths(pivot)
      ? this.wasm.pivotRowDepths(
          this.sheets.handleOf(sheet),
          index,
          first,
          Math.max(first, rows.end - layout.headerRows),
        )
      : undefined;
    return (row, col) =>
      pivotLabelFormat(
        pivot,
        formats,
        layout,
        [row, col],
        (data_row) => depths?.[data_row - first],
      );
  }

  /** The source number format of each row and column field of `pivot`; see `pivotAxisFormats`. */
  axisFormatsOf(pivot: PivotDefinition): PivotAxisFormats | null {
    return pivotAxisFormats(pivot, this.sheets.workbook.sheets, (owner, row, col) =>
      this.own_number_format(owner, row, col),
    );
  }

  /** The number format of a cell's own style, without its column's. */
  private own_number_format(sheet: SheetId, row: number, col: number): string | undefined {
    if (this.sheets.find(sheet) === undefined) return undefined;
    const [id = 0] = this.wasm.rangeStyleIds(this.sheets.handleOf(sheet), row, col, row, col);
    return this.styles.get(id).numberFormat;
  }

  private merge_hyperlink_styles(window: StyleOverlayWindow, sheet: SheetId): void {
    const merged = new Map<string, number>();
    for (const hyperlink of this.sheets.sheetMeta(sheet).hyperlinks ?? []) {
      if (hyperlink.range.sheet !== sheet) continue;
      const { start, end } = hyperlink.range;
      // A link without its own style still overlays the default link look.
      const key = JSON.stringify(hyperlink.style ?? null);
      overlay_rect(
        window,
        merged,
        [Math.min(start.row, end.row), Math.min(start.col, end.col)],
        [Math.max(start.row, end.row), Math.max(start.col, end.col)],
        () => key,
        // Native XLSX hyperlink fonts can live on the cell, not the link.
        // Defaults must not erase those explicit font properties.
        (base) => ({ ...DEFAULT_HYPERLINK_STYLE, ...base, ...hyperlink.style }),
      );
    }
  }

  /**
   * Restyle the cells conditional-format rules hold at: each matched rule's
   * style, the colour of a colour scale, and the bar or icon of a data bar
   * or icon set, the earlier rule winning a field two rules set.
   */
  private merge_cond_matches(
    sheet: SheetId,
    window: DecodedPackedWindow,
    conditional_values: Float64Array,
    styles: ConditionalCellStyle[],
  ): void {
    const rules = this.rules_of(sheet).filter((rule) => rule.range.sheet === sheet);
    const { condActive: active, condMatches: matches, styleIds: style_ids, numbers } = window;
    const words = Math.ceil(active.length / 32);
    // Each active scale's resolved thresholds, by its place among the active rules.
    const painter = conditionalPaint.loaded;
    const thresholds = painter ? painter.activeThresholds(rules, active, conditional_values) : [];

    // A cell's merged style depends on its value only where a scale holds.
    const has_scales = thresholds.some(Boolean);
    const contributions = (cell_masks: Uint32Array, value: number): ConditionalCellStyle[] => {
      const parts: ConditionalCellStyle[] = [];
      cell_masks.forEach((mask, word) => {
        for (let bit = 0; bit < 32 && mask >>> bit !== 0; bit++) {
          if (((mask >>> bit) & 1) === 0) continue;
          const local = word * 32 + bit;
          parts.push(
            rule_contribution(rules[active[local] ?? -1], thresholds[local], value, painter),
          );
        }
      });
      return parts;
    };

    const merged_ids = new Map<number | string, number>();
    for (let cell = 0; cell < style_ids.length; cell++) {
      const cell_masks = matches.subarray(cell * words, cell * words + words);
      if (cell_masks.every((mask) => mask === 0)) continue;

      const base = style_ids[cell]!;
      const value = numbers[cell] ?? 0;
      // A scale's part depends on the value, so it joins the key; the parts
      // are worked out once per key, not per cell.
      const masks_key =
        words === 1
          ? base * 0x1_0000_0000 + (cell_masks[0] ?? 0)
          : `${base}|${cell_masks.join(",")}`;
      const key = has_scales ? `${masks_key}|${value}` : masks_key;
      let merged_id = merged_ids.get(key);
      if (merged_id === undefined) {
        const parts = contributions(cell_masks, value);
        let merged = styles[base] ?? {};
        for (let part = parts.length - 1; part >= 0; part--) merged = { ...merged, ...parts[part] };
        merged_id = styles.length;
        styles.push(merged);
        merged_ids.set(key, merged_id);
      }
      style_ids[cell] = merged_id;
    }
  }
}

/** A window style: a cell style with what conditional formats draw in the cell. */
type ConditionalCellStyle = CellStyle & ConditionalPaint;

/**
 * What `rule` adds to the style of a cell it holds at, showing `value`:
 * its style, or for a colour scale, data bar or icon set what `painter`
 * draws for `value` given its resolved `thresholds`.
 */
function rule_contribution(
  rule: ConditionalFormatRule | undefined,
  thresholds: Float64Array | undefined,
  value: number,
  painter: typeof conditionalPaint.loaded,
): ConditionalCellStyle {
  if (!rule) return {};
  const when = rule.when;
  if (!isVisualPredicate(when)) return rule.style;
  return painter && thresholds ? painter.visualPaint(when, thresholds, value) : {};
}

/** What the engine reads of each rule, so a change re-sends the rules. */
function conditional_rules_signature(rules: readonly ConditionalFormatRule[]): string {
  return JSON.stringify(
    rules.map((rule) => [rule.range, rule.ranges, rule.when, rule.stopIfTrue === true]),
  );
}

/** `range` as `[r0, c0, r1, c1]`, lowest first. */
function normalized_bounds(range: Range): [number, number, number, number] {
  return [
    Math.min(range.start.row, range.end.row),
    Math.min(range.start.col, range.end.col),
    Math.max(range.start.row, range.end.row),
    Math.max(range.start.col, range.end.col),
  ];
}

/** The cells of one window read that per-window style overlays restyle. */
interface StyleOverlayWindow {
  readonly rows: { start: number; end: number };
  readonly cols: readonly number[];
  /** View row to data row, when a sort or filter view orders the rows. */
  readonly order: Uint32Array | undefined;
  readonly styleIds: Uint32Array;
  readonly styles: CellStyle[];
}

/**
 * The window's rows: the first and last data rows it shows inside
 * `[first, last]`, or null when it shows none.
 */
function window_data_rows(
  window: StyleOverlayWindow,
  first: number,
  last: number,
): { first: number; last: number } | null {
  const { rows, order } = window;
  let low = Infinity;
  let high = -1;
  for (let view_row = rows.start; view_row < rows.end; view_row++) {
    const data_row = order?.[view_row] ?? view_row;
    if (data_row < first || data_row > last) continue;
    low = Math.min(low, data_row);
    high = Math.max(high, data_row);
  }
  return high < 0 ? null : { first: low, last: high };
}

/**
 * Restyle the window cells inside the data rectangle `[first, last]` (row,
 * column). `key_at` names the overlay of a cell by its data row and column,
 * or undefined to skip it; each base style and key becomes one merged style,
 * shared through `merged`.
 */
function overlay_rect(
  window: StyleOverlayWindow,
  merged: Map<string, number>,
  first: readonly [row: number, col: number],
  last: readonly [row: number, col: number],
  key_at: (row: number, col: number) => string | undefined,
  style_for: (base: CellStyle | undefined, key: string) => CellStyle,
): void {
  const { rows, cols, order, styleIds: style_ids, styles } = window;
  if (cols.length === 0) return;
  const row_count = Math.min(rows.end - rows.start, Math.floor(style_ids.length / cols.length));
  for (let row_index = 0; row_index < row_count; row_index++) {
    const data_row = order?.[rows.start + row_index] ?? rows.start + row_index;
    if (data_row < first[0] || data_row > last[0]) continue;
    for (let col_index = 0; col_index < cols.length; col_index++) {
      const col = cols[col_index] ?? -1;
      const key = col < first[1] || col > last[1] ? undefined : key_at(data_row, col);
      if (key === undefined) continue;
      const offset = row_index * cols.length + col_index;
      const base = style_ids[offset] ?? 0;
      const id = `${base}:${key}`;
      let index = merged.get(id);
      if (index === undefined) {
        index = styles.length;
        styles.push(style_for(styles[base], key));
        merged.set(id, index);
      }
      style_ids[offset] = index;
    }
  }
}
