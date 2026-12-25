// What core remembers about a snapshot it built or validated itself, so the
// next owner of that snapshot does not repeat the work: a store that loads
// what a reader checked, and a writer that validates what a store built.
// Every record is kept here, where no code outside core can add one.

import { type DocumentValidationError, measurePlainWorkbookSnapshot } from "./document-protocol.js";
import type { SnapshotValidationOptions } from "./snapshot-limits.js";
import type { WorkbookSnapshot } from "./types/document.js";
import type { SnapshotCells } from "./xlsx-cells.js";

/**
 * A snapshot that snapshot validation accepted, with its JSON size as
 * measured before that check. Only Sheetwrite builds one, around a snapshot
 * nothing else holds, so a store built from it repeats only the checks that
 * depend on its own options instead of walking every cell again.
 */
export class CheckedSnapshot {
  constructor(
    readonly snapshot: WorkbookSnapshot,
    readonly serializedBytes: number,
    /** The cells of `snapshot`, when the engine has them and the snapshot has none. */
    readonly cells?: SnapshotCells,
  ) {}
}

/** The snapshots File > Open admitted, each with its check, until a store claims it. */
const opened_snapshots = new WeakMap<object, CheckedSnapshot>();

/** What `checkBuiltWorkbookSnapshot` returns: the check of the accepted snapshot, or the errors. */
export type BuiltSnapshotCheck =
  | { ok: true; checked: CheckedSnapshot; repairs?: DocumentValidationError[] }
  | { ok: false; errors: DocumentValidationError[] };

/**
 * `validatePlainWorkbookSnapshot`, with the accepted snapshot returned as a
 * `CheckedSnapshot`: the proof that this validation accepted it, with the
 * size it measured. The workbook backend returns it from `readCheckedFile`,
 * and core's File > Open loads it into a store without validating every cell
 * a second time. So use it only on a snapshot that your code built, and let
 * no other code reach it before the store has loaded it.
 *
 * @internal For Sheetwrite's own codecs, through `@sheetwrite/core/codec`;
 *   no compatibility promise.
 */
export function checkBuiltWorkbookSnapshot(
  input: unknown,
  options: SnapshotValidationOptions = {},
  cells?: SnapshotCells,
): BuiltSnapshotCheck {
  const { result, serializedBytes: serialized_bytes } = measurePlainWorkbookSnapshot(
    input,
    options,
    cells === undefined,
  );
  if (!result.ok) return result;

  return {
    ok: true,
    checked: new CheckedSnapshot(result.value, serialized_bytes, cells),
    ...(result.repairs ? { repairs: result.repairs } : {}),
  };
}

/**
 * Admit what the workbook backend's `readCheckedFile` returned to core's own
 * File > Open, so the store that loads the snapshot next takes the check in
 * place of its own validation.
 *
 * @returns The snapshot to load.
 */
export function admitOpenedSnapshot(read: CheckedSnapshot): WorkbookSnapshot {
  opened_snapshots.set(read.snapshot, read);
  return read.snapshot;
}

/**
 * The check of `input`, when File > Open admitted this snapshot for the store
 * that asks. Given once: the same snapshot handed to a second store is a
 * snapshot from outside.
 */
export function claimOpenedSnapshot(input: unknown): CheckedSnapshot | undefined {
  if (typeof input !== "object" || input === null) return undefined;
  const checked = opened_snapshots.get(input);
  opened_snapshots.delete(input);
  return checked;
}

/** Frees the cells that File > Open admitted with `input`, when no store claimed them. */
export function discardOpenedSnapshot(input: unknown): void {
  claimOpenedSnapshot(input)?.cells?.cells.dispose();
}

/** Snapshots core built from a store for an export, until a backend claims them. */
const store_built_snapshots = new WeakSet<object>();

/**
 * Record that core built `snapshot` from a `SheetwriteStore` in this call:
 * every object in it is a fresh copy that no other code has reached. Core's
 * XLSX export does, for the snapshot it hands to the workbook backend.
 */
export function markStoreBuiltSnapshot(snapshot: WorkbookSnapshot): void {
  store_built_snapshots.add(snapshot);
}

/**
 * Whether core built `snapshot` from a store for this export, so that
 * `validatePlainWorkbookSnapshot` applies to it. True once per snapshot: the
 * backend that validates it claims it, and the same object passed again, or
 * a copy of it, is a snapshot from outside.
 *
 * @internal For Sheetwrite's own codecs, through `@sheetwrite/core/codec`;
 *   no compatibility promise.
 */
export function claimStoreBuiltSnapshot(snapshot: unknown): boolean {
  return (
    typeof snapshot === "object" && snapshot !== null && store_built_snapshots.delete(snapshot)
  );
}
