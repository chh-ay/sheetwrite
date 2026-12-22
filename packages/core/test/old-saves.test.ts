import { beforeAll, expect, test } from "bun:test";

import saved from "../../../test/fixtures/saved-by-0.8.1.json" with { type: "json" };
import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import {
  HistoryArchive,
  type HistoryPutRequest,
  MemoryHistoryStorage,
} from "../src/history-archive.js";
import { initSheetwrite, type PendingCommit, SheetwriteStore } from "../src/index.js";
import { upgradeOldCommit } from "../src/old-saves.js";
import type { SheetSnapshot, WorkbookSnapshot } from "../src/types/document.js";

/**
 * The published 0.8.1 packages wrote the file: one edit for each kind of object
 * that they can save. `history` holds the requests to a history's storage while the
 * edits are made, `checkpoint` those of a history that starts with the finished
 * workbook, and `queue` the edits as they wait for a server.
 */
const { documentId: document_id, versionId: version_id, snapshot, history, queue } = saved;

beforeAll(async () => {
  await initSheetwrite();
});

/** The lists of a sheet that 0.8.1 wrote with one `range` for each entry. */
interface OldSheet {
  id: string;
  hyperlinks?: { id: string; range: unknown; style?: unknown }[];
  protectedRanges?: { id: string; range: unknown }[];
}

const by_id = <T extends { id: string }>(list: readonly T[] = []) =>
  [...list].sort((left, right) => (left.id < right.id ? -1 : 1));

/** The saved workbook with `ranges`, and with everything else as it was. */
function in_todays_form(): unknown {
  const sheets = (snapshot.sheets as OldSheet[]).map((sheet) => ({
    ...sheet,
    ...(sheet.hyperlinks && {
      hyperlinks: by_id(sheet.hyperlinks).map(({ range, style: _style, ...link }) => ({
        ...link,
        ranges: [range],
      })),
    }),
    ...(sheet.protectedRanges && {
      protectedRanges: by_id(sheet.protectedRanges).map(({ range, ...kept }) => ({
        ...kept,
        ranges: [range],
      })),
    }),
  }));

  return { ...snapshot, sheets };
}

function open(input: unknown): SheetwriteStore {
  const checked = validateWorkbookSnapshot(input);
  if (!checked.ok) throw new Error(JSON.stringify(checked.errors));

  return SheetwriteStore.fromSnapshot(checked.value, { protectionResolver: () => "allow" });
}

const without_version = ({ version: _version, documentId: _id, ...rest }: WorkbookSnapshot) => rest;

test("a workbook that 0.8.1 saved opens with everything in it", () => {
  const before = structuredClone(snapshot);

  const again = open(snapshot).exportSnapshot();

  expect(without_version(again)).toEqual(without_version(in_todays_form() as WorkbookSnapshot));
  expect(snapshot).toEqual(before);
});

/** Bytes are in the file as `{ "base64": "…" }`. */
function with_bytes(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(with_bytes);
  if (typeof value !== "object" || value === null) return value;
  if ("base64" in value) return Uint8Array.from(Buffer.from(String(value.base64), "base64"));

  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, with_bytes(item)]));
}

const objects_of = ({
  id,
  hyperlinks,
  protectedRanges: protected_ranges,
  notes,
  merges,
}: SheetSnapshot) => ({
  id,
  hyperlinks,
  protectedRanges: protected_ranges,
  notes,
  merges,
});

test.each([
  ["recorded edits", history, version_id],
  ["a whole workbook", saved.checkpoint, saved.checkpointVersionId],
])("a version history of 0.8.1 with %s can be read", async (_what, requests, id) => {
  const storage = new MemoryHistoryStorage();
  for (const request of requests) await storage.put(with_bytes(request) as HistoryPutRequest);
  const archive = await HistoryArchive.open({ documentId: document_id, storage });

  const version = await archive.readVersion(id);

  expect(version.sheets.map(objects_of)).toEqual(
    (in_todays_form() as WorkbookSnapshot).sheets.map(objects_of),
  );
});

test("edits that waited for a server in 0.8.1 can still be applied", () => {
  const store = open(saved.emptySnapshot);

  for (const commit of queue as unknown as PendingCommit[]) {
    const { operations } = upgradeOldCommit(commit);
    const result = store.applyTransaction({ patches: [...operations] }, { source: "remote" });
    expect(result.status).toBe("applied");
  }

  const { sheets } = store.exportSnapshot();
  expect(sheets.map(objects_of)).toEqual(
    (in_todays_form() as WorkbookSnapshot).sheets.map(objects_of),
  );
});
