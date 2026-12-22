// Why a copy or paste changed nothing, as the user reads it: sentences that start in lower case.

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
