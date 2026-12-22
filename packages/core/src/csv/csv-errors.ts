import { cellA1 } from "../a1.js";
import { engineGeneration, isEngineTrap, stopEngine } from "../engine.js";
import { errorMessage } from "../error-text.js";
import { SheetwriteError, type SheetwriteErrorOperation } from "../errors.js";
import type { CsvLimits } from "../types/csv.js";

export function invalidOption(
  operation: SheetwriteErrorOperation,
  option: string,
  expected: string,
): SheetwriteError {
  return new SheetwriteError(
    "invalid-argument",
    operation,
    errorMessage("csv-option-invalid", `Sheetwrite: the CSV option \`${option}\` ${expected}`),
    { context: { option } },
  );
}

function too_large(resource: keyof CsvLimits, limit: number, cell: string, hint: string) {
  return new SheetwriteError(
    "resource-limit",
    "csv-import",
    errorMessage(
      "csv-too-large",
      `Sheetwrite: the CSV file passes \`limits.${resource}\` (${limit}) at ${cell}. ${hint}`,
    ),
    { context: { resource, limit, at: cell } },
  );
}

/** The engine's refusals: what the file passes, and the row and column. */
const REFUSAL = /^(rows|columns|field|quote|cells|memory) (\d+) (\d+)$/;

function read_failure([, name, row, column]: RegExpExecArray, limits: CsvLimits): SheetwriteError {
  const cell = cellA1(Number(row), Number(column));
  const raise = "Raise the limit, or split the file.";
  switch (name) {
    case "rows":
      return too_large("maxRows", limits.maxRows, cell, raise);
    case "columns":
      return too_large("maxColumns", limits.maxColumns, cell, raise);
    case "field":
      return too_large("maxFieldUtf8Bytes", limits.maxFieldUtf8Bytes, cell, raise);
    case "quote":
      return too_large(
        "maxFieldUtf8Bytes",
        limits.maxFieldUtf8Bytes,
        cell,
        "The field starts with a quote that is not closed; correct it in the file.",
      );
    case "cells":
      return new SheetwriteError(
        "resource-limit",
        "csv-import",
        errorMessage(
          "csv-too-many-cells",
          `Sheetwrite: the CSV file has more than \`limits.maxCells\` (${limits.maxCells}) cells from ${cell} on. ${raise}`,
        ),
        {
          context: {
            resource: "maxCells",
            limit: limits.maxCells,
            at: cell,
            rowsThatFit: Number(row),
          },
        },
      );
    default:
      return new SheetwriteError(
        "resource-limit",
        "csv-import",
        errorMessage(
          "csv-out-of-memory",
          "Sheetwrite: the CSV file needs more memory than there is. Split the file.",
        ),
      );
  }
}

/** What to throw for a failure of a read that started in engine `generation`. */
export function importFailure(error: unknown, limits: CsvLimits, generation: number): unknown {
  const refusal = error instanceof Error ? REFUSAL.exec(error.message) : null;
  return refusal ? read_failure(refusal, limits) : engineFailure(error, generation);
}

/** Stops the engine for a trap; every other error is thrown as it is. */
export function engineFailure(error: unknown, generation: number = engineGeneration()): unknown {
  return isEngineTrap(error) ? stopEngine(error, generation) : error;
}
