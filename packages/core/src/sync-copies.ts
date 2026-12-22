// Copies of commits and operations for `SyncCoordinator`: what it queues or hands
// to the host shares no arrays or objects with the caller's.

import { cloneJsonValue } from "./plain-data.js";
import type { DocumentOp } from "./types/document.js";
import type { PendingCommit, SyncMutationRecord, VersionedOperation } from "./types/transaction.js";
import { utf8ByteLength } from "./utf8.js";

export function clonePendingCommit(commit: PendingCommit): PendingCommit {
  return {
    documentId: commit.documentId,
    baseVersion: commit.baseVersion,
    clientMutationId: commit.clientMutationId,
    operations: cloneJsonValue(commit.operations),
    ...(commit.versionOperationCounts
      ? { versionOperationCounts: [...commit.versionOperationCounts] }
      : {}),
    ...(commit.authorId !== undefined ? { authorId: commit.authorId } : {}),
    ...(commit.restore !== undefined ? { restore: { ...commit.restore } } : {}),
  };
}

export function cloneMutationRecord(record: SyncMutationRecord): SyncMutationRecord {
  return {
    ...clonePendingCommit(record),
    status: record.status,
  };
}

export function cloneVersionedOperation(operation: VersionedOperation): VersionedOperation {
  return {
    version: operation.version,
    operations: cloneJsonValue(operation.operations),
    ...(operation.clientMutationId ? { clientMutationId: operation.clientMutationId } : {}),
    ...(operation.batch ? { batch: { ...operation.batch } } : {}),
    ...(operation.authorId !== undefined ? { authorId: operation.authorId } : {}),
    ...(operation.committedAt !== undefined ? { committedAt: operation.committedAt } : {}),
  };
}

/**
 * Deep-frozen JSON copy of applied operations with the exact JSON bytes of
 * each one, taken from the copy's own encoding instead of a second walk.
 */
export function immutableOperations(operations: readonly DocumentOp[]): {
  operations: readonly DocumentOp[];
  sizes: number[];
} {
  const copies: DocumentOp[] = new Array(operations.length);
  const sizes: number[] = new Array(operations.length);
  for (let index = 0; index < operations.length; index++) {
    const json = JSON.stringify(operations[index]);
    sizes[index] = utf8ByteLength(json, Number.POSITIVE_INFINITY);
    copies[index] = JSON.parse(json) as DocumentOp;
  }
  return { operations: deep_freeze(copies), sizes };
}

function deep_freeze<T>(value: T): T {
  if (value && typeof value === "object" && !Object.isFrozen(value)) {
    // Iterate arrays in place: `Object.values` copies a million-cell block.
    const children = Array.isArray(value) ? value : Object.values(value);
    for (const child of children) {
      if (child && typeof child === "object") deep_freeze(child);
    }
    Object.freeze(value);
  }
  return value;
}
