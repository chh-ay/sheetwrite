/** English texts of the sync protocol, sync coordinator and collaboration messages, by id. */
export const SYNC_ERROR_MESSAGES = {
  "sync-durable-commit-not-plain-object": "Durable queue returned an invalid pending commit",
  "sync-durable-commit-wrong-document": "Durable queue returned a commit for the wrong document",
  "sync-durable-batch-counts-invalid":
    "Durable queue returned invalid atomic batch version operation counts",
  "sync-limits-not-plain-object": "Sync limits must be a plain object",
  "sync-limit-unknown": "Unknown sync limit {key}",
  "sync-limit-not-positive-integer": "Sync limit {key} must be a positive safe integer",
  "sync-batch-limits-too-large":
    "Sync batch limits cannot exceed {maxVersions} versions or {maxBytes} bytes, the largest batch a Grid applies",
  "sync-document-id-empty": "documentId must be a nonempty string",
  "sync-version-not-nonnegative-integer": "{field} must be a nonnegative safe integer",
  "sync-version-cannot-advance": "Server version cannot advance safely",
  "sync-mutation-id-invalid":
    "clientMutationId must be nonempty and at most {maxBytes} UTF-8 bytes",
  "sync-author-id-invalid": "authorId must be nonempty and at most {maxBytes} UTF-8 bytes",
  "sync-restore-not-plain-object": "Restore provenance must be a plain object",
  "sync-restore-scope-invalid": "Restore scope must be workbook, sheet or range",
  "sync-operations-not-array": "operations must be an array",
  "sync-operation-limit": "operations exceeds the {max} operation limit",
  "sync-operation-not-plain-object": "Each document operation must be a plain object",
  "sync-operation-invalid": "Invalid document operation at {path}: {reason}",
  "sync-versioned-not-plain-object": "Versioned operation must be a plain object",
  "sync-batch-not-plain-object": "Versioned operation batch must be a plain object",
  "sync-batch-member-invalid":
    "Versioned operation batch needs an index below a count of at least 2",
  "sync-batch-version-limit": "Atomic batch exceeds the {max} version limit",
  "sync-response-not-plain-object": "Persistence response must be a plain object",
  "sync-conflict-snapshot-invalid": "Conflict snapshot is invalid",
  "sync-conflict-snapshot-rejected": "{reason}",
  "sync-conflict-tail-not-array": "operationsSinceBase must be an array",
  "sync-conflict-tail-version-limit": "Conflict operation tail exceeds the version count limit",
  "sync-conflict-tail-operation-limit": "Conflict operation tail exceeds the operation count limit",
  "sync-conflict-tail-byte-limit": "Conflict operation tail exceeds the byte limit",
  "sync-response-status-invalid": "Persistence response status is invalid",
  "sync-response-canonical-operations": "Persistence responses cannot contain canonical operations",
  "sync-conflict-version-before-base":
    "Conflict currentVersion cannot precede the pending baseVersion",
  "sync-conflict-snapshot-version-mismatch": "Conflict snapshot version must equal currentVersion",
  "sync-conflict-empty-tail-advances":
    "An empty conflict operation tail cannot advance currentVersion",
  "sync-conflict-tail-not-contiguous":
    "Conflict operationsSinceBase must be contiguous from the pending baseVersion",
  "sync-conflict-tail-wrong-end": "Conflict operationsSinceBase must end at currentVersion",
  "sync-field-not-enumerable-data": "{key} must be an enumerable data field",
  "sync-input-invalid": "Synchronization input is invalid",
  "sync-payload-limit": "Encoded operation payload exceeds the {limit} byte limit",
  "sync-operations-not-json": "Operations must contain JSON-safe values",
  "sync-batch-adapter-unsupported":
    "Mutation {clientMutationId} spans several server versions, and the persistence adapter cannot commit an atomic batch",
  "sync-response-mutation-mismatch":
    "Persistence response for {responseMutationId} does not match requested mutation {requestedMutationId}",
  "sync-canonical-operations-not-applied":
    "Sheetwrite sync canonical operations for {clientMutationId} were not applied",
  "sync-remote-version-too-far":
    "Remote version {version} exceeds the future-version distance limit",
  "sync-durable-queue-not-array": "Durable queue did not return an array",
  "sync-durable-queue-count-limit": "Durable queue record count exceeds the pending commit limit",
  "sync-durable-queue-operation-limit":
    "Durable queue operations exceed the aggregate pending limit",
  "sync-durable-queue-byte-limit": "Durable queue bytes exceed the aggregate pending limit",
  "sync-durable-queue-duplicate-mutation":
    "Durable queue contains duplicate mutation ID {clientMutationId}",
  "sync-remote-mutation-late":
    "Remote mutation {clientMutationId} is older than the retained acknowledgement window",
  "sync-acknowledged-mutation-future":
    "Acknowledged mutation {clientMutationId} arrived at an unexpected future version",
  "sync-remote-operation-not-applied": "Remote operation {version} was not applied by the grid",
  "sync-remote-batch-not-continued": "Remote version {version} does not continue an atomic batch",
  "sync-remote-batch-byte-limit": "Remote atomic batch exceeds the {max} byte limit",
  "sync-remote-batch-not-applied":
    "Remote atomic batch {firstVersion}-{lastVersion} was not applied by the grid",
  "sync-inbound-version-limit": "Inbound version count limit exceeded",
  "sync-inbound-operation-limit": "Inbound operation count limit exceeded",
  "sync-inbound-byte-limit": "Inbound byte limit exceeded",
  "sync-gap-recovery-too-many": "Version-gap recovery returned too many operations",
  "collaboration-presence-actor-id-required": "Presence actor ID is required",
} as const;
