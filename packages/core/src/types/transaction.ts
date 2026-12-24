// Transaction, persistence, synchronization, and change-event contracts.
// No runtime values live here.

import type { CellValue } from "./cell.js";
import type { CellAddress } from "./coordinates.js";
import type { CommitReason, DocumentOp, MutationIssue, WorkbookSnapshot } from "./document.js";
import type { Style } from "./style.js";

/**
 * Public ceilings shared by transaction producers, persistence, transport,
 * and replay. Limits measure the submitted operation array itself, not the
 * logical cell area covered by compact operations.
 */
export interface TransactionResourceLimits {
  /** DocumentOp objects in one atomic transaction; defaults to 10,000. */
  maxOperations: number;
  /** UTF-8 bytes in the JSON-encoded DocumentOp array; defaults to 8 MiB. */
  maxEncodedBytes: number;
}

/**
 * Low-level Store transaction. `epoch` provides optional optimistic
 * concurrency at the storage boundary.
 *
 * Calling `Store.applyTransaction` bypasses Grid read-only checks and Grid
 * undo/redo history. Edits from your code should use `Grid.applyTransaction`.
 *
 * @example
 * ```ts
 * import type { Store, SheetId, Transaction } from "@sheetwrite/core";
 *
 * function setAmount(store: Store, sheet: SheetId) {
 *   const transaction: Transaction = {
 *     patches: [{ op: "set", addr: { sheet, row: 0, col: 0 }, value: { kind: "literal", value: 25 } }],
 *   };
 *   return store.applyTransaction(transaction);
 * }
 * ```
 * @see Grid.applyTransaction
 */
export interface Transaction {
  /** Ordered document operations submitted as one store commit. */
  patches: DocumentOp[];
  /** Expected current store epoch; a mismatch returns a conflict without applying patches. */
  epoch?: number;
}

/** Outcome of applying a document transaction, including conflict, rejection, and no-op states. */
export type ApplyTransactionResult =
  | {
      status: "applied";
      epoch: number;
      transaction: Transaction;
      warnings?: MutationIssue[];
      rejections?: MutationIssue[];
    }
  | { status: "conflict"; expectedEpoch: number; actualEpoch: number }
  | {
      status: "rejected";
      epoch: number;
      issues: MutationIssue[];
    }
  | {
      status: "noop";
      epoch: number;
      reason: "empty" | "out-of-bounds" | "read-only";
    };

/** Whether a committed change was made here or came from your server. */
export type OperationSource = "local" | "remote";

/** Source and commit classification used when applying a transaction. */
export interface TransactionApplicationOptions {
  /** `remote` for edits your server already saved; `local` for edits by the user or your code. */
  source?: OperationSource;
  /** Event classification; defaults to `api`. */
  commitReason?: CommitReason;
  /** Internal replay of the saved local queue: skip the remote load path but emit remote events. */
  localReplay?: boolean;
}

/** How to classify the remote operations you apply. */
export interface RemoteOperationOptions {
  /** How the `change` event classifies the commit; defaults to `"api"`. */
  commitReason?: CommitReason;
  /** Reapply a saved local edit as unsent work, not as data the server already holds. */
  localReplay?: boolean;
}

/** The version a restore commit brings back and how much of the document it covers. */
export interface RestoreProvenance {
  /** ID of the restored history version. */
  versionId: string;
  scope: "workbook" | "sheet" | "range";
}

/** Local operations, never changed once made, waiting for your server to acknowledge them. */
export interface PendingCommit {
  /** ID of the document the operations change. */
  documentId: string;
  /** Server version the operations were made against; the commit lands at `baseVersion + 1`. */
  baseVersion: number;
  /** Unique ID of this local change; a resend with the same ID must not apply twice. */
  clientMutationId: string;
  /** The document operations, in the order they were applied locally. */
  readonly operations: readonly DocumentOp[];
  /**
   * Present only when the operations are too large for one server version.
   * Each entry is the operation count of one consecutive version of an atomic
   * batch, in order; the counts add up to `operations.length`. A server
   * applies and publishes all of these versions, or none of them.
   */
  readonly versionOperationCounts?: readonly number[];
  /**
   * Authenticated ID of the person who made the change, from
   * `SyncCoordinatorOptions.authorId`. The authority confirms or replaces it
   * before it records history. At most `maxMutationIdBytes` UTF-8 bytes.
   */
  readonly authorId?: string;
  /**
   * Present when the commit restores a history version. A restore is never
   * rebased: a conflicting restore makes the client reload and restore again.
   */
  readonly restore?: RestoreProvenance;
}

/** Lifecycle state of one local mutation in the synchronization queue. */
export type SyncMutationStatus =
  | "persisting"
  | "pending"
  | "sending"
  | "conflicted"
  | "storage-error";

/** Pending commit paired with its current synchronization status. */
export interface SyncMutationRecord extends PendingCommit {
  /** Where the change is in the queue, such as `"sending"` or `"conflicted"`. */
  status: SyncMutationStatus;
}

/** Position of one server version inside an atomic multi-version batch. */
export interface VersionBatchMember {
  /** Zero-based position of this version in the batch. */
  index: number;
  /** Number of consecutive versions in the batch; at least 2. */
  count: number;
}

/** Remote document operations paired with a contiguous server version. */
export interface VersionedOperation {
  /** Server version these operations produce; versions arrive one after another. */
  version: number;
  /** The document operations of this version, in order. */
  readonly operations: readonly DocumentOp[];
  /** ID of the local change that produced the version, so its author can recognise it. */
  clientMutationId?: string;
  /**
   * Present when this version is one member of an atomic batch. Every member
   * carries the same `clientMutationId` and `count`. Receivers apply the batch
   * only after its last member arrives.
   */
  batch?: VersionBatchMember;
  /** Author the authority recorded for this version; every batch member carries the same one. */
  authorId?: string;
  /** Authority commit time, in milliseconds since the epoch. */
  committedAt?: number;
}

/** Cancellable pending commit submitted to a persistence adapter. */
export interface PersistenceCommitRequest extends PendingCommit {
  /** Aborts when the coordinator stops waiting, for example when it is destroyed. */
  signal?: AbortSignal;
}

/**
 * One transaction as the document authority committed it: its revisions, its
 * author and its time. History archives record these, never optimistic edits.
 */
export interface CommittedTransaction {
  /** Revision the transaction applies to. */
  baseRevision: number;
  /** Revision after the transaction; an atomic batch advances up to 16 revisions. */
  revision: number;
  /** Stable mutation ID of the commit, at most 256 code units. */
  mutationId: string;
  /** Authenticated ID of the person who made the change, at most 256 code units. */
  authorId: string;
  /** Commit time in milliseconds since the epoch; never before the previous commit. */
  time: number;
  /** The committed document operations, in order. */
  operations: readonly DocumentOp[];
  /** Present when the transaction restores a history version. */
  restore?: RestoreProvenance;
}

/**
 * Durable record of committed transactions, written as part of the commit. When
 * `record` rejects, the authority does not publish or acknowledge the commit.
 * `capture` returns the committed document after the transaction and is called
 * only when the journal needs a checkpoint. `HistoryArchive` from
 * `@sheetwrite/core/history` implements this interface.
 */
export interface CommitJournal {
  /** Stores one committed transaction; call `capture` only when a checkpoint is due. */
  record(commit: CommittedTransaction, capture: () => WorkbookSnapshot): Promise<void>;
}

/** Cancellable commit of one atomic batch that spans several server versions. */
export interface PersistenceBatchCommitRequest extends PersistenceCommitRequest {
  readonly versionOperationCounts: readonly number[];
}

/**
 * Applied, duplicate, or conflict acknowledgement from persistence. `applied`
 * confirms the submitted operations unchanged; normalization must conflict.
 */
export type PersistenceCommitResponse =
  | { status: "applied"; version: number; clientMutationId: string }
  | { status: "duplicate"; version: number; clientMutationId: string }
  | {
      status: "conflict";
      currentVersion: number;
      operationsSinceBase?: readonly VersionedOperation[];
      snapshot?: WorkbookSnapshot;
    };

/**
 * What your app implements to load and save a versioned workbook.
 *
 * @example
 * ```ts
 * import { MemoryPersistenceAdapter, type PersistenceAdapter, type WorkbookSnapshot } from "@sheetwrite/core";
 *
 * async function loadLocal(snapshot: WorkbookSnapshot) {
 *   if (!snapshot.documentId) throw new Error("A document ID is required");
 *   const adapter: PersistenceAdapter = new MemoryPersistenceAdapter(snapshot);
 *   return adapter.load(snapshot.documentId);
 * }
 * ```
 * @see MemoryPersistenceAdapter
 * @see SyncCoordinator
 */
export interface PersistenceAdapter {
  /** Returns the current snapshot of the document, with its `version` set. */
  load(documentId: string, signal?: AbortSignal): Promise<WorkbookSnapshot>;
  /** Applies one pending commit at `baseVersion + 1`, or reports a duplicate or a conflict. */
  commit(request: PersistenceCommitRequest): Promise<PersistenceCommitResponse>;
  /**
   * Commit an atomic batch at versions `baseVersion + 1` through
   * `baseVersion + versionOperationCounts.length`. Apply every member or none,
   * publish every member with its `batch` position, and acknowledge with the
   * last version. `SyncCoordinator` rejects a local transaction that needs more
   * than one version when the adapter does not implement this method.
   */
  commitBatch?(request: PersistenceBatchCommitRequest): Promise<PersistenceCommitResponse>;
}

/**
 * What your app implements to deliver your server's ordered operations. Sources that
 * can pause intake should await the listener promise to preserve backpressure.
 */
export interface RemoteOperationSource {
  /**
   * Subscribes `listener` to new versions. It is called for each new version,
   * in order; the return value is a function that stops the subscription (or
   * `undefined` when `signal` does that).
   */
  subscribe(
    listener: (operation: VersionedOperation) => void | Promise<void>,
    signal?: AbortSignal,
  ): undefined | (() => void);
}

/**
 * An undoable transaction submitted through a Grid.
 *
 * Grid transactions deliberately have no epoch: optimistic reconciliation is
 * a low-level Store concern, while Grid commits are normal edits from your code
 * that participate in read-only policy and undo/redo history.
 */
export interface GridTransaction {
  /** Document operations, applied in order as one undo step. */
  patches: DocumentOp[];
}

/** One committed cell edit, carrying enough to roll back. */
export interface CellChange {
  /** Data address of the changed cell, in sheet rows, not view rows. */
  addr: CellAddress;
  /** The cell's content before the commit; `null` when the datasource had not delivered it yet. */
  oldValue: CellValue | null;
  /** The cell's content after the commit. */
  newValue: CellValue;
  /** The cell's own format before the commit; `null` where it had none. */
  oldStyle?: Style | null;
  /** The cell's own format after the commit; `null` where it has none. */
  newStyle?: Style | null;
}

/** Payload of the `change` event; flows OUT for API submission/reconcile. */
export interface ChangeEvent {
  /** Operations that actually committed after policy and bounds filtering. */
  transaction: Transaction;
  /**
   * Cell-level before/after effects; empty for commits that only change
   * metadata. `setBlock`, `restoreBlock`, `clearRange`, `moveCells`,
   * `moveRows`, `moveColumns` and `permuteRows` add their cells only while
   * {@link Store.setDetailedChangeCapture} is on; `set` and `setRange` always
   * do. Undo and redo follow the operations they replay.
   * `transaction.patches` always holds every operation.
   */
  changes: CellChange[];
  /** What produced this commit — see {@link CommitReason}. */
  commitReason: CommitReason;
  /** Remote input is observable but never belongs in outgoing local persistence. */
  source: OperationSource;
  /** Store epoch after the commit; emitted store and grid changes include it. */
  epoch?: number;
}
