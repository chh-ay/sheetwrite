/** English texts of the persistence, IndexedDB pending storage and JSON byte budgets messages, by id. */
export const PERSISTENCE_ERROR_MESSAGES = {
  "persistence-snapshot-rejected": "{reason}",
  "persistence-grid-resource-limit": "{reason}",
  "persistence-memory-snapshot-document-id-required": "Memory snapshots require documentId",
  "persistence-document-unknown": "Unknown document: {documentId}",
  "persistence-history-author-required": "Recorded history needs the author of each commit",
  "persistence-commit-rejected": "Persistence commit was rejected",
  "persistence-commit-failed": "Persistence commit could not be applied or recorded",
  "persistence-batch-version-counts-invalid":
    "Atomic batch was rejected: its version counts must split the operations into 2 to {maxVersions} versions",
  "persistence-batch-version-operation-limit":
    "Atomic batch was rejected: a version needs 1 to {maxOperations} operations",
  "persistence-batch-version-byte-limit":
    "Atomic batch was rejected: a version exceeds {maxBytes} bytes",
  "persistence-batch-operations-not-json": "Atomic batch was rejected: its operations are not JSON",
  "persistence-batch-byte-limit": "Atomic batch was rejected: it exceeds {maxBytes} bytes",
  "persistence-operation-aborted": "Persistence operation aborted",
  "persistence-indexeddb-batch-counts-invalid":
    "Pending queue record has invalid atomic batch version operation counts",
  "persistence-indexeddb-put-failed": "Unable to persist pending Sheetwrite commit",
  "persistence-indexeddb-remove-failed": "Unable to remove acknowledged Sheetwrite commit",
  "persistence-indexeddb-replacement-invalid":
    "Replacement commits must be unique and belong to the target document",
  "persistence-indexeddb-inspect-failed": "Unable to inspect pending queue",
  "persistence-indexeddb-queue-changed": "Pending queue changed before atomic replacement",
  "persistence-indexeddb-replace-failed": "Unable to atomically replace pending Sheetwrite commits",
  "persistence-indexeddb-open-closed": "IndexedDB open for {database} was closed",
  "persistence-indexeddb-unavailable":
    "IndexedDB is unavailable; use a host PendingCommitStorage adapter",
  "persistence-indexeddb-upgrade-blocked":
    "IndexedDB upgrade for {database} is blocked by another tab",
  "persistence-indexeddb-open-failed": "Unable to open IndexedDB",
  "persistence-indexeddb-load-limits-invalid":
    "Pending commit load limits must be nonnegative safe integers",
  "persistence-indexeddb-record-invalid": "Pending queue record is invalid",
  "persistence-indexeddb-schema-newer":
    "Pending queue record schema {version} is newer than {supported}",
  "persistence-indexeddb-record-operations-invalid": "Pending queue record operations are invalid",
  "persistence-indexeddb-record-limit": "Pending queue exceeds the {max} record limit",
  "persistence-indexeddb-operation-limit": "Pending queue exceeds the {max} operation limit",
  "persistence-indexeddb-byte-limit": "Pending queue exceeds the {max} byte limit",
  "persistence-indexeddb-record-not-json": "Pending queue record is not JSON-safe",
  "persistence-indexeddb-operation-aborted": "IndexedDB operation was aborted",
  "persistence-indexeddb-cursor-failed": "IndexedDB cursor failed",
  "persistence-indexeddb-request-failed": "IndexedDB request failed",
  "persistence-indexeddb-transaction-aborted": "IndexedDB transaction was aborted",
  "persistence-indexeddb-transaction-failed": "IndexedDB transaction failed",
} as const;
