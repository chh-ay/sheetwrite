/** English texts of the grid, add-on and engine-loading messages, by id. */
export const GRID_ERROR_MESSAGES = {
  "addon-listed-twice": 'Sheetwrite: add-on "{addon}" is listed more than once.',
  "addon-not-installed": 'Sheetwrite: add-on "{addon}" is not installed.',
  "grid-engine-initialization-required":
    "Sheetwrite: await initSheetwrite() before createGrid(). Calling load() from @sheetwrite/wasm or @sheetwrite/formulas does not initialize core.",
  "grid-size-needs-height-or-fill": "Sheetwrite: provide exactly one of height or fill",
  "canvas-context-unavailable": "Sheetwrite: 2D canvas context is unavailable",
  "charts-addon-not-installed":
    "Sheetwrite: charts add-on not installed. Install @sheetwrite/charts and call initSheetwrite({ addons: [chartsAddon()] }) before calling openChartViews.",
  "sheet-chart-invalid": "Sheetwrite: invalid chart on sheet {sheet}",
  "cell-renderer-node-not-element": "Sheetwrite: CellRenderer.dom() must return an HTMLElement",
  "cell-renderer-node-not-unique":
    "Sheetwrite: CellRenderer.dom() must return a unique HTMLElement for each cell",
  "cell-renderer-node-attached":
    "Sheetwrite: CellRenderer.dom() must return a fresh detached HTMLElement",
  "formula-preview-needs-store": "Sheetwrite: previewFormula needs a SheetwriteStore",
  "formula-preview-cell-invalid":
    "Sheetwrite: previewFormula needs a whole-number row and column from 0",
  "resource-diagnostics-need-store": "Runtime resource diagnostics require a SheetwriteStore",
  "store-snapshot-export-unsupported":
    "Sheetwrite: the injected Store does not support snapshot export",
  "ribbon-compact-width-invalid": "Ribbon compactWidth must be a positive finite number",
  "paint-worker-start-failed": "Sheetwrite: paint worker could not start",
  "paint-worker-ready-timeout": "Sheetwrite: paint worker did not become ready",
  "paint-worker-canvas-transfer-failed": "Sheetwrite: paint worker could not take the canvas",
  "paint-worker-error": "{reason}",
  "paint-worker-uncaught-error": "Sheetwrite: paint worker stopped with an uncaught error",
  "paint-worker-reply-unreadable": "Sheetwrite: paint worker sent a reply that cannot be read",
  "paint-worker-reply-unknown": "Sheetwrite: paint worker sent an unknown reply",
  "paint-worker-fatal": "{reason}",
  "paint-worker-fatal-failure": "Sheetwrite: paint worker reported a fatal failure",
  "datasource-row-count-invalid": "Datasource row count must be a finite safe integer",
  "datasource-row-bounds-invalid": "Datasource row bounds must be finite and safely representable",
  "datasource-schema-keys-invalid": "Datasource schema keys must be non-empty and unique",
  "datasource-column-indices-invalid":
    "Datasource column indices must reference the current schema",
  "datasource-protocol-2-required": "Datasource must declare protocol 2 capabilities",
  "datasource-column-capability-invalid":
    "Datasource column capability must be windowed or full-width",
  "datasource-page-no-progress": "Datasource page made no coverage progress",
  "datasource-page-not-protocol-2": "Datasource page must use protocol 2 arrays",
  "datasource-page-start-invalid": "Datasource page start must be a safe integer",
  "datasource-page-rows-exceed-request": "Datasource page rows exceed requested coverage",
  "datasource-schema-changed-while-pending": "Datasource schema changed while a page was pending",
  "datasource-page-column-bands-malformed": "Datasource page contains malformed column bands",
  "datasource-page-columns-exceed-request": "Datasource page column coverage exceeds the request",
  "datasource-page-column-keys-mismatch":
    "Datasource page column keys do not match the current schema",
  "datasource-page-row-not-object": "Datasource page rows must be keyed objects",
  "datasource-page-row-keys-mismatch": "Datasource page row keys do not match declared coverage",
  "datasource-page-row-key-undeclared": "Datasource page row contains an undeclared key",
  "datasource-page-row-key-missing": "Datasource page row is missing a declared key",
  "legacy-datasource-page-invalid":
    "Legacy datasource page must contain a safe start and rows array",
  "legacy-datasource-row-not-object": "Legacy datasource rows must be keyed objects",
  "legacy-datasource-row-key-undeclared": "Legacy datasource row contains an undeclared key",
  "host-functions-need-store": "Host functions need a SheetwriteStore",
  "restore-block-byte-limit": "Restore block exceeds the decoded byte limit",
  "datasource-request-error": "{reason}",
  "datasource-request-failed-unknown": "Sheetwrite datasource-request failed",
} as const;
