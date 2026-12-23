import { errorMessage, type SheetwriteErrorMessage } from "./error-text.js";

const shown = (count: number) => count.toLocaleString("en-US");

/** What a person reads when a workbook has, or would have, too many filled cells. */
export function tooManyFilledCells(filled: number, max: number): SheetwriteErrorMessage {
  return errorMessage(
    "too-many-filled-cells",
    `The workbook would have ${shown(filled)} filled cells, and at most ${shown(max)} fit. Delete cells or formats you no longer need, or split the data over several workbooks.`,
  );
}
