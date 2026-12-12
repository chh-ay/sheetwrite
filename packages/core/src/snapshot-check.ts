// What core remembers about a snapshot it built or validated itself, so the
// next owner of that snapshot does not repeat the work: a store that loads
// what a reader checked, and a writer that validates what a store built.
// Every record is kept here, where no code outside core can add one.

import {
  type DocumentValidationError,
  measureBuiltWorkbookSnapshot,
  type SnapshotValidationOptions,
} from "./document-protocol.js";
import type { WorkbookSnapshot } from "./types/document.js";

/**
 * A snapshot that snapshot validation accepted, with its JSON size as
 * measured before that check. Only Sheetwrite builds one, around a snapshot
 * nothing else holds, so a store built from it repeats only the checks that
 * depend on its own options instead of walking every cell again.
 *
 * Constructing one proves nothing: a store takes only those `checkedSnapshot`
 * made and those File > Open admitted (`admitOpenedSnapshot`).
 */
export class CheckedSnapshot {
  constructor(
    readonly snapshot: WorkbookSnapshot,
    readonly serializedBytes: number,
  ) {
    // The fields say what was checked, so nothing may point them elsewhere.
    Object.freeze(this);
  }
}

/** The checks `checkedSnapshot` made: a store takes each as often as it is given. */
const validated_checks = new WeakSet<object>();
/** The checks `checkBuiltWorkbookSnapshot` made that File > Open has not admitted. */
const built_checks = new WeakSet<object>();
/** The snapshots File > Open admitted, each with its check, until a store claims it. */
const opened_snapshots = new WeakMap<object, CheckedSnapshot>();

/**
 * The check of a snapshot that `validateWorkbookSnapshot` accepted in this
 * call and that no other code has reached, as version history rebuilds one.
 * `serialized_bytes` is its JSON size as measured before that validation.
 */
export function checkedSnapshot(
  snapshot: WorkbookSnapshot,
  serialized_bytes: number,
): CheckedSnapshot {
  const checked = new CheckedSnapshot(snapshot, serialized_bytes);
  validated_checks.add(checked);
  return checked;
}

/** Whether `input` is a check `checkedSnapshot` made. */
export function isCheckedSnapshot(input: unknown): input is CheckedSnapshot {
  return typeof input === "object" && input !== null && validated_checks.has(input);
}

/** What `checkBuiltWorkbookSnapshot` returns: the check of the accepted snapshot, or the errors. */
export type BuiltSnapshotCheck =
  | { ok: true; checked: CheckedSnapshot }
  | { ok: false; errors: DocumentValidationError[] };

/**
 * `validateBuiltWorkbookSnapshot`, with the accepted snapshot returned as a
 * `CheckedSnapshot`: the proof that this validation accepted it, with the
 * size it measured. The workbook backend returns it from `readCheckedFile`,
 * and core's File > Open loads it into a store without validating every cell
 * a second time. The same rule holds: never use it on a snapshot that came
 * from outside your code, and let no other code reach the snapshot before
 * the store has loaded it.
 *
 * @internal For Sheetwrite's own codecs, through `@sheetwrite/core/codec`;
 *   no compatibility promise.
 */
export function checkBuiltWorkbookSnapshot(
  input: unknown,
  options: SnapshotValidationOptions = {},
): BuiltSnapshotCheck {
  const { result, serializedBytes: serialized_bytes } = measureBuiltWorkbookSnapshot(
    input,
    options,
  );
  if (!result.ok) return result;
  const checked = new CheckedSnapshot(result.value, serialized_bytes);
  built_checks.add(checked);
  return { ok: true, checked };
}

/**
 * Admit what the workbook backend's `readCheckedFile` returned to core's own
 * File > Open, so the store that loads the snapshot next takes the check in
 * place of its own validation. Only a check `checkBuiltWorkbookSnapshot` made
 * is admitted, and only once.
 *
 * @returns The snapshot to load. When `read` is anything else, such as an
 *   object built to look like a check, its snapshot is not admitted and the
 *   store validates it as a snapshot from outside.
 */
export function admitOpenedSnapshot(read: CheckedSnapshot): WorkbookSnapshot {
  if (built_checks.delete(read)) opened_snapshots.set(read.snapshot, read);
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
 * `validateBuiltWorkbookSnapshot` applies to it. True once per snapshot: the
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
