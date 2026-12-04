// Every English error text, by message id. Only the `development` condition,
// Node, Bun and `errorMessagesAddon()` load this module; other builds import
// its types alone. Each area keeps its texts in its own file.

import {
  DOCUMENT_ERROR_MESSAGES,
  GRID_ERROR_MESSAGES,
  HISTORY_ERROR_MESSAGES,
  PERSISTENCE_ERROR_MESSAGES,
  QUERIES_ERROR_MESSAGES,
  SYNC_ERROR_MESSAGES,
  XLSX_ERROR_MESSAGES,
} from "./error-messages/index.js";

/** Every English error text, keyed by its stable message id. */
export const SHEETWRITE_ERROR_MESSAGES = {
  ...DOCUMENT_ERROR_MESSAGES,
  ...GRID_ERROR_MESSAGES,
  ...HISTORY_ERROR_MESSAGES,
  ...PERSISTENCE_ERROR_MESSAGES,
  ...QUERIES_ERROR_MESSAGES,
  ...SYNC_ERROR_MESSAGES,
  ...XLSX_ERROR_MESSAGES,
} as const satisfies Readonly<Record<string, string>>;

/** The stable id of a message Sheetwrite writes. */
export type SheetwriteMessageId = keyof typeof SHEETWRITE_ERROR_MESSAGES;
