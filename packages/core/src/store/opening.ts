import { SnapshotValidationError } from "../document-protocol.js";
import {
  couldFillEngine,
  hasRoomToOpen,
  isAllocationFailure,
  noRoomError,
} from "../engine-room.js";
import { buildOnEngineInstance, getEngine } from "../engine.js";
import type { CheckedSnapshot } from "../snapshot-check.js";

/** Throws when opening `saved`, as `open` does, needs more memory than is left. Nothing changes. */
export function assertRoomToOpen(saved: CheckedSnapshot, open: () => void): void {
  const engine = getEngine();
  // A sheet with few cells far apart can take memory for the places between them.
  const places = saved.snapshot.sheets.reduce(
    (total, { rowCount, columns }) => total + rowCount * columns.length,
    0,
  );
  if (!couldFillEngine(engine, saved.serializedBytes + places)) return;

  const has_room = hasRoomToOpen(engine, (rehearsal) => buildOnEngineInstance(rehearsal, open));
  if (!has_room) throw noRoomError("snapshot-allocate");
}

/** What `fromSnapshot` throws for `error`: a document that is too large is an invalid one. */
export function openingFailure(error: unknown): unknown {
  if (!isAllocationFailure(error)) return error;

  const message = error instanceof Error ? error.message : "Snapshot allocation failed";
  return new SnapshotValidationError([{ path: "$", code: "resource-limit", message }], {
    cause: error,
  });
}
