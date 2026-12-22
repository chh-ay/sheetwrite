// How formula help and Function Arguments write the result a formula would have.

import type { FormulaPreview, FormulaPreviewValue } from "./store/formula-preview-result.js";

/** Characters of a text result shown before it is shortened. */
const TEXT_CHARS = 80;
/** Significant digits of a number, as the grid shows them. */
const DIGITS = 15;

function value_text(value: FormulaPreviewValue): string {
  if (value === null) return "0";
  if (typeof value === "number") return String(Number(value.toPrecision(DIGITS)));
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  if (typeof value === "object") return value.error;

  const shown = value.length > TEXT_CHARS ? `${value.slice(0, TEXT_CHARS)}…` : value;
  return `"${shown}"`;
}

/** The line for a result; empty when there is nothing to show. */
export function previewLine(preview: FormulaPreview): string {
  switch (preview.status) {
    case "value":
      return `= ${value_text(preview.value)}`;
    case "array":
      return `= ${value_text(preview.first)} … (${preview.rows} × ${preview.cols} array)`;
    case "unavailable":
      switch (preview.reason) {
        case "unsafe-function":
          return "No preview: this formula calls a function that runs only in the cell.";
        case "cost-limit":
          return "No preview: this formula is too large to calculate while you type.";
        case "loading":
          return "No preview yet: the cells it reads are still loading.";
        case "syntax":
          return "";
      }
  }
}
