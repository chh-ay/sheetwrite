// Why a copy or paste changed nothing, as the user reads it: sentences that start in lower case.

import type { DelimitedTextResourceError } from "./delimited-text.js";
import { stillLoading, type UnloadedCells } from "./store/unloaded-cells.js";
import type { ApplyTransactionResult } from "./types/transaction.js";

export function copyRefusalReason(cells: UnloadedCells): string {
  return `${stillLoading(cells)}. Copy again when the values show.`;
}

export function commitRefusalReason(
  result: Exclude<ApplyTransactionResult, { status: "applied" }>,
): string {
  switch (result.status) {
    case "rejected": {
      const message = result.issues[0]?.message ?? "the change was refused";
      return message.endsWith(".") ? message : `${message}.`;
    }
    case "conflict":
      return "the sheet changed meanwhile. Paste again.";
    case "noop":
      switch (result.reason) {
        case "read-only":
          return "the sheet is read-only.";
        default:
          return "the paste does not fit on the sheet.";
      }
  }
}

/** Text is measured only up to its limit, so its size is "more than" the limit. */
export function pasteTooLargeReason(error: DelimitedTextResourceError): string {
  const count = (value: number): string => value.toLocaleString("en-US");
  const megabytes = `${(error.limit / (1024 * 1024)).toLocaleString("en-US", { maximumFractionDigits: 1 })} MB`;
  switch (error.resource) {
    case "maxRows":
      return `this paste has ${count(error.actual)} rows, and a paste can have at most ${count(error.limit)}.`;
    case "maxColumns":
      return `this paste has ${count(error.actual)} columns, and a paste can have at most ${count(error.limit)}.`;
    case "maxCells":
      return `this paste has ${count(error.actual)} cells, and a paste can have at most ${count(error.limit)}.`;
    case "maxFieldBytes":
      return `a cell of this paste has more than ${megabytes} of text, the most a cell can have.`;
    default:
      return `this paste has more than ${megabytes} of text, the most a paste can have.`;
  }
}
