import { shiftA1Refs } from "./a1.js";
import { isArraySize } from "./array-formulas.js";
import { cellErrorCode } from "./cell-error.js";
import { formulaValue } from "./packed-cell.js";
import type { CellValue } from "./types/cell.js";

/** The cell value in our own clipboard data, or null when it holds none. */
export function parseClipboardValue(value: unknown): CellValue | null {
  if (!value || typeof value !== "object") return null;
  const candidate = value as {
    kind?: unknown;
    value?: unknown;
    error?: unknown;
    src?: unknown;
    array?: unknown;
    target?: { sheet?: unknown; row?: unknown; col?: unknown };
  };

  if (candidate.kind === "literal") {
    const literal = candidate.value;
    return literal === null ||
      typeof literal === "string" ||
      (typeof literal === "number" && Number.isFinite(literal)) ||
      typeof literal === "boolean"
      ? { kind: "literal", value: literal }
      : null;
  }

  if (candidate.kind === "error") {
    const error = typeof candidate.error === "string" ? cellErrorCode(candidate.error) : null;
    return error === candidate.error && error !== null ? { kind: "error", error } : null;
  }

  if (candidate.kind === "formula") {
    return typeof candidate.src === "string" && candidate.src.startsWith("=")
      ? formulaValue(candidate.src, isArraySize(candidate.array) ? candidate.array : undefined)
      : null;
  }

  return null;
}

/** Re-anchor a copied value's relative A1 refs by (d_row, d_col); literals pass through. */
export function shiftValue(value: CellValue, d_row: number, d_col: number): CellValue {
  if (value.kind === "formula") {
    return { ...value, src: shiftA1Refs(value.src, d_row, d_col) };
  }
  return value;
}
