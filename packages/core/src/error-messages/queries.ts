/** English texts of the @sheetwrite/queries messages, by id. */
export const QUERIES_ERROR_MESSAGES = {
  "query-failed": "Sheetwrite query: {diagnostic}",
  "query-session-missing":
    "Sheetwrite: this grid has no query session. Install queriesAddon({ fetchSource }) through initSheetwrite before creating the grid.",
  "query-session-disposed": "Sheetwrite: this query session was disposed",
} as const;
