import type { CellErrorCode, CellValue } from "./types/cell.js";
import type { PackedCellBlock } from "./types/document.js";

/**
 * The sparse sources of a packed block, by row-major offset. A kind the block
 * has none of is `undefined`, so a block of plain literals costs no lookup.
 */
export interface PackedSources {
  readonly formulas: ReadonlyMap<number, string> | undefined;
  readonly errors: ReadonlyMap<number, CellErrorCode> | undefined;
}

/** Index the formula and typed error tuples of `block` by offset, once per block. */
export function packedSources(block: PackedCellBlock): PackedSources {
  return {
    formulas: block.formulas?.length ? new Map(block.formulas) : undefined,
    errors: block.errors?.length ? new Map(block.errors) : undefined,
  };
}

/** The value of the cell at row-major `offset` of `block`. */
export function packedCellValue(
  block: PackedCellBlock,
  sources: PackedSources,
  offset: number,
): CellValue {
  const formula = sources.formulas?.get(offset);
  if (formula !== undefined) return { kind: "formula", src: formula };
  const error = sources.errors?.get(offset);
  if (error !== undefined) return { kind: "error", error };
  return { kind: "literal", value: block.values[offset] ?? null };
}
