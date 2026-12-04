/** English texts of the version history, history archive and IndexedDB history messages, by id. */
export const HISTORY_ERROR_MESSAGES = {
  "history-adapter-returned-invalid-manifest": "History adapter returned an invalid manifest",
  "history-adapter-returned-invalid-record": "History adapter returned an invalid record",
  "history-adapter-returned-invalid-version": "History adapter returned an invalid version",
  "history-archived-transaction-envelope-missing": "Archived transaction envelope is missing",
  "history-archived-transaction-exceeds-declared-size":
    "Archived transaction exceeds its declared size",
  "history-archived-transaction-exceeds-replay-reservation":
    "Archived transaction exceeds its replay reservation",
  "history-archived-transaction-incomplete": "Archived transaction is incomplete",
  "history-archived-transaction-not-replayed-completely":
    "Archived transaction could not be replayed completely",
  "history-baseline-already-exists-invalid-time":
    "History baseline already exists or has an invalid time",
  "history-baseline-required-before-naming-version":
    "History baseline is required before naming a version",
  "history-baseline-required-before-recording": "History baseline is required before recording",
  "history-cannot-raise-atomic-transaction-ceiling":
    "History cannot raise the atomic transaction ceiling",
  "history-checkpoint-belongs-another-document": "History checkpoint belongs to another document",
  "history-checkpoint-not-describe-committed-document-revision":
    "History checkpoint does not describe the committed document revision",
  "history-checkpoint-not-valid-workbook-snapshot":
    "History checkpoint is not a valid workbook snapshot",
  "history-committed-snapshot-provider-required-when-checkpoint-due":
    "A committed snapshot provider is required when a checkpoint is due",
  "history-decode-exceeds-working-set-reservation":
    "History decode exceeds the working-set reservation",
  "history-dependency-graph-too-deep": "History dependency graph is too deep",
  "history-diff-cursor-not-belong-versions": "The diff cursor does not belong to these versions",
  "history-diff-kernel-rejected-rebuilt-window": "The diff kernel rejected a rebuilt window",
  "history-diff-page-holds-1-1000-changes": "A diff page holds 1 to 1,000 changes",
  "history-document-changed-while-version-was-read":
    "The document changed while the version was read",
  "history-expansion-exceeds-declared-size": "History expansion exceeds its declared size",
  "history-expansion-invalid-size": "History expansion has an invalid size",
  "history-expected-archived-operation-segment": "Expected an archived operation segment",
  "history-expected-metadata-block": "Expected history metadata block",
  "history-head-cannot-move-backwards": "History head cannot move backwards",
  "history-historical-cells-exceed-reconstruction-reservation":
    "Historical cells exceed the reconstruction reservation",
  "history-historical-cells-not-read": "Historical cells could not be read",
  "history-indexeddb-open-blocked": "IndexedDB history open is blocked",
  "history-indexeddb-request-failed": "IndexedDB history request failed",
  "history-indexeddb-storage-not-available": "IndexedDB history storage is not available",
  "history-indexeddb-storage-quota-exhausted": "IndexedDB history storage quota is exhausted",
  "history-indexeddb-transaction-aborted": "IndexedDB history transaction aborted",
  "history-indexeddb-transaction-failed": "IndexedDB history transaction failed",
  "history-invalid-archived-document-operations": "Invalid archived document operations",
  "history-invalid-archived-operation-json": "Invalid archived operation JSON",
  "history-invalid-archived-transaction-envelope": "Invalid archived transaction envelope",
  "history-invalid-cell-page": "Invalid history cell page",
  "history-invalid-cell-page-reference": "Invalid history cell page reference",
  "history-invalid-checkpoint-manifest": "Invalid history checkpoint manifest",
  "history-invalid-compressed-payload": "Invalid compressed history payload",
  "history-invalid-historical-sheet-dimensions": "Invalid historical sheet dimensions",
  "history-invalid-historical-workbook-metadata": "Invalid historical workbook metadata",
  "history-invalid-historical-workbook-metadata-reference":
    "Invalid historical workbook metadata reference",
  "history-invalid-json": "Invalid history JSON",
  "history-invalid-listing-revision-interval": "Invalid history listing revision interval",
  "history-invalid-metadata-block": "Invalid history metadata block",
  "history-invalid-metadata-block-list": "Invalid metadata block list",
  "history-invalid-metadata-slice": "Invalid history metadata slice",
  "history-invalid-reader-token": "Invalid history reader token",
  "history-invalid-record-cursor": "Invalid history record cursor",
  "history-invalid-record-envelope": "Invalid history record envelope",
  "history-invalid-record-index": "Invalid history record index",
  "history-invalid-recorder-cursor": "Invalid history recorder cursor",
  "history-invalid-reference-count": "Invalid history reference count",
  "history-invalid-revision-references": "Invalid history revision references",
  "history-invalid-sheet-manifest": "Invalid history sheet manifest",
  "history-invalid-sheet-metadata-reference": "Invalid history sheet metadata reference",
  "history-invalid-version-cursor": "Invalid history version cursor",
  "history-invalid-version-marker": "Invalid history version marker",
  "history-json-exceeds-byte-ceiling-not-serializable":
    "History JSON exceeds its byte ceiling or is not serializable",
  "history-later-version-precedes-earlier-one": "The later version precedes the earlier one",
  "history-limits-must-positive-safe-integers": "History limits must be positive safe integers",
  "history-log-not-reach-version-marker": "History log does not reach its version marker",
  "history-manifest-advanced": "History manifest advanced",
  "history-manifest-advanced-before-prune": "History manifest advanced before prune",
  "history-marker-exceeds-metadata-page-limit": "A history marker exceeds the metadata page limit",
  "history-marker-id-was-reused": "History marker ID was reused",
  "history-metadata-cursor-stale-belongs-another-listing":
    "History metadata cursor is stale or belongs to another listing",
  "history-metadata-page-exceeds-bounds": "History metadata page exceeds its bounds",
  "history-one-publication-exceeds-byte-ceiling":
    "One history publication exceeds its byte ceiling",
  "history-pinned-current-head-exceeds-archive-capacity":
    "Pinned history or the current head exceeds archive capacity",
  "history-positive-read-byte-ceiling-required": "A positive read byte ceiling is required",
  "history-publication-exceeds-working-set-reservation":
    "History publication exceeds the working-set reservation",
  "history-publication-includes-unreachable-record": "Publication includes an unreachable record",
  "history-published-references-missing-record": "Published history references a missing record",
  "history-range-must-lie-inside-sheet-now-in-version":
    "The range must lie inside the sheet now and in this version",
  "history-ranges-sheet-must-exist-now-in-version":
    "The range's sheet must exist now and in this version",
  "history-read-exceeds-byte-ceiling": "History read exceeds its byte ceiling",
  "history-reader-lease-expired": "History reader lease expired",
  "history-rebuilt-version-no-document-engine": "A rebuilt version has no document engine",
  "history-rebuilt-version-not-read": "A rebuilt version could not be read",
  "history-reconstructed-snapshot-invalid": "Reconstructed history snapshot is invalid",
  "history-record-digest-not-match": "History record digest does not match",
  "history-record-exceeds-metadata-page-ceiling":
    "A history record exceeds the metadata page ceiling",
  "history-record-not-exist": "History record does not exist",
  "history-record-not-json": "History record is not JSON",
  "history-replay-exceeds-input-reservation": "History replay exceeds its input reservation",
  "history-requires-bounded-document-id": "History requires a bounded document ID",
  "history-requires-contiguous-authored-committed-transaction":
    "History requires a contiguous, authored committed transaction",
  "history-restore-needs-synchronized-document-no-pending-conflicted-edits":
    "Restore needs a synchronized document with no pending or conflicted edits",
  "history-restore-range-cuts-object":
    "The range cuts a {object} at rows {firstRow}-{lastRow}, columns {firstColumn}-{lastColumn}; widen the range to include it",
  "history-restore-sheet-kind-changed":
    "Sheet {sheet} changed between a worksheet and a dashboard since this version",
  "history-restore-sheet-missing-in-version": "Sheet {sheetId} did not exist in this version",
  "history-restore-sheet-name-taken": "Another sheet is named {name}; rename it before restoring",
  "history-restored-cell-block-not-fit-one-server-version":
    "A restored cell block does not fit one server version",
  "history-segment-exceeds-byte-ceiling": "History segment exceeds its byte ceiling",
  "history-snapshot-exceeds-working-set-reservation":
    "History snapshot exceeds its working-set reservation",
  "history-too-many-concurrent-readers": "Too many concurrent history readers",
  "history-transaction-exceeds-working-set-reservation":
    "History transaction exceeds its working-set reservation",
  "history-transaction-references-unowned-log-segment":
    "Transaction references an unowned log segment",
  "history-unable-open-indexeddb": "Unable to open IndexedDB history",
  "history-unowned-metadata-block": "Unowned history metadata block",
  "history-unowned-sheet": "Unowned history sheet",
  "history-unowned-workbook-metadata": "Unowned workbook metadata",
  "history-version-ahead-head": "Version is ahead of the history head",
  "history-version-not-exist": "History version does not exist",
} as const;
