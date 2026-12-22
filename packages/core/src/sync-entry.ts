/**
 * `@sheetwrite/core/sync`: saving to your server, collaboration and rebase. A grid that only
 * imports `@sheetwrite/core` never loads this code.
 */
export {
  type CommentAdapter,
  type CommentAnchor,
  type CommentAuthorRef,
  CommentCoordinator,
  type CommentCoordinatorEvent,
  type CommentCoordinatorOptions,
  type CommentListResult,
  type CommentMessage,
  type CommentMutation,
  type CommentMutationRequest,
  type CommentMutationResponse,
  type CommentThread,
  type PresenceActor,
  PresenceCoordinator,
  type PresenceCoordinatorEvent,
  type PresenceCoordinatorOptions,
  type PresenceMessage,
  type PresencePrivacyOptions,
  type PresenceTransport,
  type VersionedCommentEvent,
} from "./collaboration.js";

export {
  type DocumentRebaseResult,
  type RebaseConflict,
  type RebaseConflictCode,
  rebaseDocumentOperations,
} from "./rebase.js";

export {
  type PendingCommitLoadOptions,
  type PendingCommitStorage,
  type SyncActivityState,
  type SyncConflictRecovery,
  type SyncConflictReloadReason,
  SyncCoordinator,
  type SyncCoordinatorEvent,
  type SyncCoordinatorOptions,
  type SyncFlushResult,
  SyncPendingCapacityError,
  type SyncPendingCapacityState,
  type SyncStateSnapshot,
  type SyncVersionGapRequest,
  type SyncWaitingReason,
} from "./sync.js";

export { type SyncConnectionState } from "./sync-connection.js";

export {
  DEFAULT_SYNC_COORDINATOR_LIMITS,
  type SyncCoordinatorLimits,
  type SyncPendingQueueLimits,
  SyncProtocolError,
  type SyncProtocolErrorCode,
} from "./sync-protocol.js";
