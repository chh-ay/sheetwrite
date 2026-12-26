// Unless marked JS-only, these values cross the WASM boundary and must change
// together with their Rust owner. Cell kinds mirror crates/base/src/cell_kind.rs;
// bulk store paths, window reads and the paint worker all encode cells with
// these tags.
export const KIND_EMPTY = 0 as const;
export const KIND_NUMBER = 1 as const;
export const KIND_STRING = 2 as const;
export const KIND_BOOL = 3 as const;
/** A typed error constant such as `#N/A`; its number is the engine's error slot. */
export const KIND_ERROR = 4 as const;
export const KIND_FORMULA = 8 as const;

/**
 * The errors of crates/base/src/cell_error.rs, by slot. A `KIND_ERROR` cell's
 * number is its slot; `pivotStatus` sends slot + 1.
 */
export const ERROR_SENTINELS: readonly string[] = [
  "#DIV/0!",
  "#REF!",
  "#NUM!",
  "#VALUE!",
  "#NAME?",
  "#N/A",
  "#SPILL!",
  "#CALC!",
  "#GETTING_DATA",
  "#NULL!",
  "#BUSY!",
  // A formula that waits. Only the engine gives a cell this slot.
  "#GETTING_DATA",
];

/** Column filter kinds read by `filterRowsMulti` (`FILTER_*` in crates/engine/src/query/filter.rs). */
export const FILTER_VALUES = 0 as const;
export const FILTER_CONTAINS = 1 as const;
export const FILTER_COMPARE = 2 as const;
export const FILTER_EMPTY = 3 as const;
export const FILTER_NON_EMPTY = 4 as const;
export const FILTER_CUSTOM = 5 as const;
export const FILTER_MONTHS = 6 as const;

export const NO_STRING = 0xffffffff as const;

/** Missing row or column result of a spill-anchor lookup. */
export const NO_CELL_COORDINATE = 0xffffffff as const;
/** Paged cell states returned by `cell_state` in crates/engine/src/store.rs. */
export const CELL_STATE_UNLOADED = 0 as const;
export const CELL_STATE_LOADED_EMPTY = 1 as const;
export const CELL_STATE_LOCAL_EDIT = 3 as const;

/** What `sync_conditional_rules` in window-reader.ts found. */
export const CONDITIONAL_HAS_RULES = 1 as const;
export const CONDITIONAL_RULES_UPDATED = 2 as const;
/** A rule draws a colour scale, data bar or icon set, so windows return thresholds. */
export const CONDITIONAL_HAS_SCALES = 4 as const;
