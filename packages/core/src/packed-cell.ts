import type { ArraySize, CellErrorCode, CellValue } from "./types/cell.js";
import type { PackedCellBlock } from "./types/document.js";

type PackedFormula = NonNullable<PackedCellBlock["formulas"]>[number];

/**
 * The sparse sources of a packed block, by row-major offset. A kind the block
 * has none of is `undefined`, so a block of plain literals costs no lookup.
 */
export interface PackedSources {
  readonly formulas: ReadonlyMap<number, PackedFormula> | undefined;
  readonly errors: ReadonlyMap<number, CellErrorCode> | undefined;
}

/** Index the formula and typed error tuples of `block` by offset, once per block. */
export function packedSources(block: PackedCellBlock): PackedSources {
  return {
    formulas: block.formulas?.length
      ? new Map(block.formulas.map((formula) => [formula[0], formula]))
      : undefined,
    errors: block.errors?.length ? new Map(block.errors) : undefined,
  };
}

/** The value of a cell with the formula `src`, which fills `array` when it is an array formula. */
export function formulaValue(src: string, array: ArraySize | undefined): CellValue {
  return array ? { kind: "formula", src, array } : { kind: "formula", src };
}

/** The value of the cell at row-major `offset` of `block`. */
export function packedCellValue(
  block: PackedCellBlock,
  sources: PackedSources,
  offset: number,
): CellValue {
  const formula = sources.formulas?.get(offset);
  if (formula !== undefined) return formulaValue(formula[1], formula[2]);
  const error = sources.errors?.get(offset);
  if (error !== undefined) return { kind: "error", error };
  return { kind: "literal", value: block.values[offset] ?? null };
}
