/** English texts of the document protocol, store, transaction, import and export messages, by id. */
export const DOCUMENT_ERROR_MESSAGES = {
  "transaction-limit-invalid":
    "Transaction resource limit {resource} must be a non-negative safe integer",
  "transaction-operations-not-array": "Transaction patches must be an array of DocumentOps",
  "json-payload-limit-exceeded": "Encoded JSON exceeds the {limit} byte limit",
  "json-value-invalid": "{reason}",
  "set-block-entry-unreadable": "setBlock array entry {index} could not be read",
  "restore-block-invalid": "Invalid restore block",
  "restore-block-cell-limit": "Restore block exceeds the cell limit",
  "snapshot-limit-exceeded": "Snapshot {resource} limit {limit} exceeded by {actual}",
  "snapshot-allocation-failed":
    "Snapshot allocation failed for {actual} within {resource} limit {limit}",
  "snapshot-invalid": "Invalid workbook snapshot",
  "snapshot-issue": "{reason}",
  "snapshot-storage-invalid": "Snapshot storage must be dense or paged",
  "snapshot-limit-invalid": "{resource} must be a non-negative safe integer",
  "replace-needs-editable-grid":
    "Disconnect collaboration before import; import needs an editable grid-owned document without a datasource.",
  "store-initialization-required":
    "Sheetwrite: await initSheetwrite() before constructing SheetwriteStore. Calling load() from @sheetwrite/wasm or @sheetwrite/formulas does not initialize core.",
  "store-reference-simulation-limit-invalid":
    "Sheetwrite: referenceSimulationLimit must be a positive safe integer",
  "store-columnar-needs-dense": "Sheetwrite: ColumnarData requires dense storage",
  "store-sheet-name-invalid": "invalid sheet name: {name}",
  "store-external-links-invalid": "invalid external link values",
  "store-table-invalid": "invalid workbook table: {table}",
  "store-named-range-invalid": "invalid named range: {name}",
  "store-data-model-invalid": "invalid data model",
  "store-calculation-settings-invalid": "invalid calculation settings",
  "store-spill-blocker-limit": "spill blocker resource limit exceeded for sheet: {sheet}",
  "store-pivot-invalid": "invalid pivot {sheet}.pivots[{index}]: {reason}",
  "store-saved-pivot-rejected": "saved pivot payload rejected for sheet: {sheet}",
  "store-pivot-payload-rejected": "pivot payload rejected for sheet: {sheet}",
  "store-volatile-date-invalid": "invalid volatile recalculation date",
  "store-columns-over-capacity": "the engine cannot hold the added columns",
  "store-packed-row-index-limit": "sheet {sheet} exceeds the packed inverse row limit of {limit}",
  "store-datasource-cells-unloaded": "Sheetwrite: {sheet} has unloaded datasource cells",
  "store-datasource-page-row-start-invalid": "datasource page contains an invalid row start",
  "store-datasource-page-column-bounds-invalid": "datasource page contains invalid column bounds",
  "store-datasource-page-column-keys-invalid": "datasource page contains invalid column keys",
  "store-datasource-page-cells-missing": "datasource page omits declared cell data",
  "store-datasource-page-cells-undeclared": "datasource page contains undeclared cell data",
  "unknown-sheet": "Sheetwrite: unknown sheet {sheet}",
  "operation-failed": "Sheetwrite {operation} failed",
  "row-bridge-max-recent-transactions-invalid":
    "Sheetwrite: maxRecentTransactions must be a positive safe integer",
  "row-bridge-column-keys-duplicate":
    "Sheetwrite: row bridge columns must have unique semantic keys",
  "row-bridge-row-id-invalid":
    "Sheetwrite: getRowId must return a stable string or number at row {index}",
  "row-bridge-row-id-duplicate": 'Sheetwrite: duplicate row ID "{id}"',
  "row-bridge-created-row-id-invalid":
    "Sheetwrite: createRowId must return a stable string or number",
  "row-bridge-inserted-row-id-duplicate": 'Sheetwrite: duplicate inserted row ID "{id}"',
  "delimited-text-limit-exceeded":
    "Sheetwrite: delimited-text {operation} {resource} limit is {limit}; observed {actual}",
  "delimited-text-limit-invalid":
    "Sheetwrite: delimited-text {resource} must be a positive safe integer",
  "csv-export-view-changed": "Sheetwrite: sheet view changed during CSV export",
  "workbook-table-limit-exceeded": "Sheetwrite: workbook table limit is {limit}; observed {actual}",
  "workbook-table-invalid": "Sheetwrite: invalid or namespace-conflicting workbook table {table}",
  "xlsx-addon-not-installed":
    "Sheetwrite: XLSX add-on not installed. Install @sheetwrite/xlsx and call initSheetwrite({ addons: [xlsxAddon()] }) before calling {function}.",
  "xlsx-export-store-disposed": "The store was disposed during the export",
  "xlsx-limit-exceeded":
    "Sheetwrite: XLSX {operation} {resource} limit is {limit}; observed {actual}",
  "external-link-resolve-failed": "The values of {book} could not be resolved",
  "external-link-grid-destroyed": "The grid was destroyed while the links resolved",
  "external-link-update-rejected": "The document rejected the new link values ({status})",
  "hyperlink-target-unsafe": "Sheetwrite: hyperlink target is malformed or unsafe",
  "hyperlink-internal-target-unavailable": "Sheetwrite: internal hyperlink target is unavailable",
  "resource-memory-protocol-length": "Store memory protocol length {length}; expected {expected}",
  "resource-memory-protocol-unsupported": "Unsupported store memory protocol {version}",
  "resource-memory-owner-count": "Store memory owner count {count}; expected {expected}",
  "resource-hash-estimate-unsupported": "Unsupported hash-table estimate {version}",
  "resource-memory-totals-drift":
    "Store memory totals drift: encoded {logical}/{allocated}, owners {ownerLogical}/{ownerAllocated}",
  "resource-schema-unsupported": "Unsupported runtime resource schema {version}",
  "resource-owner-counted-twice": "Resource owner counted twice: {owner}",
  "resource-wasm-bytes-unaccounted": "Unaccounted WASM bytes: {bytes}",
  "resource-totals-mismatch":
    "Runtime resource totals double-count or omit bytes: {logical}/{allocated} != {ownerLogical}/{ownerAllocated}",
  "resource-diff-operation-mismatch": "Cannot diff {before} against {after}",
  "resource-owner-name-empty": "Resource owner name must not be empty",
  "resource-owner-allocated-below-logical":
    "{owner} allocated bytes {allocated} are below logical {logical}",
  "resource-value-invalid": "{name} must be a non-negative safe integer; received {value}",
  "resource-counter-overflow": "{name} exceeded Number.MAX_SAFE_INTEGER",
  "engine-stopped":
    "Sheetwrite: the engine stopped after an internal failure. Call initSheetwrite() again and recreate the grid from a saved document.",
  "engine-initialization-required":
    "Sheetwrite: await initSheetwrite() first. Calling load() from @sheetwrite/wasm or @sheetwrite/formulas does not initialize core.",
  "engine-selection-fixed":
    "Sheetwrite: select one engine before initialization; the engine cannot change.",
  "engine-concurrent-source":
    "Sheetwrite: concurrent load() with a different source while initialization is in flight",
  "engine-memory-release-failed":
    "Sheetwrite: engine memory release preparation failed; live stores are unchanged",
  "shortcut-modifier-repeated": "Repeated shortcut modifier: {modifier}.",
  "shortcut-modifier-unknown": "Unknown shortcut modifier: {modifier}.",
  "shortcut-compact-invalid": "A compact shortcut must contain modifiers followed by one key.",
  "shortcut-key-invalid": "A shortcut must contain one non-empty key without surrounding spaces.",
  "shortcut-bound-twice": "Shortcut {shortcut} is bound to both {previous} and {command}.",
  "host-function-metadata-not-object": "Function metadata must be an object",
  "host-function-name-invalid":
    "Function name must start with a letter or _ and use letters, digits, _ or .",
  "host-function-description-invalid": "Function description and returnKind must be strings",
  "host-function-arguments-not-array": "Function arguments must be an array",
  "host-function-examples-invalid": "Function examples must be strings",
  "host-function-argument-invalid": "Each argument needs a name and a types array",
  "host-function-refused-on-restore": "The replacement engine refused a registered function",
  "host-function-implementation-invalid": "Function implementation must be a function",
  "host-function-name-refused":
    "Function name is a built-in function, a cell reference, or not a function name",
  "host-function-needs-full-engine":
    "Host functions need the full engine: call initSheetwrite({ engine: formulas }) with @sheetwrite/formulas",
  "host-function-store-busy": "A formula function cannot use the store while formulas calculate",
  "host-function-registry-no-engine": "The registry has no engine",
} as const;
