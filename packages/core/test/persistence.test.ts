import { afterEach, beforeAll, beforeEach, describe, expect, it } from "bun:test";

import {
  createGridFromSnapshot,
  type DocumentOp,
  initSheetwrite,
  MemoryPersistenceAdapter,
  PersistenceError,
  SheetwriteStore,
  SnapshotValidationError,
  type WorkbookSnapshot,
} from "../src/index.js";
import { encodeRestoreBlock } from "../src/restore-block.js";
import { installCanvasTestStubs } from "../src/testing.js";

beforeAll(async () => {
  await initSheetwrite();
});

let restore_stubs: () => void;
beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
});
afterEach(() => restore_stubs());

function rich_snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: 1,
    documentId: "doc-1",
    version: 7,
    workbook: {
      activeSheet: "summary",
      namedRanges: [
        {
          name: "Input",
          range: { sheet: "source", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
        },
      ],
    },
    sheets: [
      {
        id: "source",
        name: "Sales",
        order: 0,
        rowCount: 4,
        columns: [
          { key: "amount", header: "Amount", width: 90, type: "number" },
          { key: "copy", header: "Copy", width: 110, type: "text" },
        ],
        frozenRows: 1,
        frozenCols: 1,
        rowMeta: [[2, { height: 36, hidden: true }]],
        merges: [{ r0: 1, c0: 0, r1: 1, c1: 1 }],
        conditionalFormats: [
          {
            range: { sheet: "source", start: { row: 1, col: 0 }, end: { row: 3, col: 0 } },
            when: { kind: "greaterThan", value: 10 },
            style: { backgroundColor: "#fef3c7" },
          },
        ],
        rowGroups: [{ start: 2, end: 3, collapsed: true }],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 2,
            cells: [
              {
                rowOffset: 0,
                colOffset: 0,
                value: { kind: "literal", value: 4 },
                style: { bold: true, backgroundColor: "#fef3c7" },
              },
              {
                rowOffset: 0,
                colOffset: 1,
                value: { kind: "formula", src: "=A1" },
                style: { italic: true },
              },
              {
                rowOffset: 3,
                colOffset: 1,
                value: { kind: "literal", value: "note" },
              },
            ],
          },
        ],
      },
      {
        id: "summary",
        name: "Summary",
        order: 1,
        rowCount: 3,
        columns: [
          { key: "result", header: "Result", width: 120, type: "number" },
          { key: "resultRef", header: "Result ref", width: 120, type: "number" },
        ],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 1,
            colCount: 2,
            cells: [
              {
                rowOffset: 0,
                colOffset: 0,
                value: { kind: "formula", src: "=Sales!A1+1" },
                style: { underline: true },
              },
              {
                rowOffset: 0,
                colOffset: 1,
                value: { kind: "formula", src: "=A1" },
              },
            ],
          },
        ],
      },
    ],
  };
}

describe("snapshot persistence boundary", () => {
  it("round-trips a rich workbook deterministically without hydration events", () => {
    const source = rich_snapshot();
    source.workbook.calculation = { iterate: true, maxIterations: 50, maxChange: 0.01 };
    const store = SheetwriteStore.fromSnapshot(JSON.parse(JSON.stringify(source)));

    expect(store.getWorkbook().activeSheet).toBe("summary");
    expect(store.getWorkbook().sheets.map((sheet) => sheet.id)).toEqual(["source", "summary"]);
    expect(store.getCell({ sheet: "source", row: 0, col: 0 })).toEqual({
      resolved: 4,
      style: { bold: true, backgroundColor: "#fef3c7" },
    });
    expect(store.getFormula({ sheet: "source", row: 0, col: 1 })).toBe("=A1");
    expect(store.getCell({ sheet: "source", row: 0, col: 1 }).resolved).toBe(4);
    expect(store.getFormula({ sheet: "summary", row: 0, col: 0 })).toBe("=Sales!A1+1");
    expect(store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(5);
    expect(store.getCell({ sheet: "summary", row: 0, col: 1 }).resolved).toBe(5);

    const first = store.exportSnapshot();
    const bytes = JSON.stringify(first);
    expect(first.sheets[0]).toMatchObject({
      frozenRows: 1,
      frozenCols: 1,
      rowMeta: [[2, { height: 36, hidden: true }]],
      merges: [{ r0: 1, c0: 0, r1: 1, c1: 1 }],
      rowGroups: [{ start: 2, end: 3, collapsed: true }],
    });
    expect(first.workbook.calculation).toEqual({
      iterate: true,
      maxIterations: 50,
      maxChange: 0.01,
    });

    const restored = SheetwriteStore.fromSnapshot(JSON.parse(bytes));
    expect(JSON.stringify(restored.exportSnapshot())).toBe(bytes);

    // Back at the defaults, the field disappears so such snapshots stay byte-identical.
    restored.applyTransaction({
      patches: [
        {
          op: "setCalculation",
          calculation: { iterate: false, maxIterations: 100, maxChange: 0.001 },
        },
      ],
    });
    expect(restored.getWorkbook().calculation).toBeUndefined();
    expect("calculation" in restored.exportSnapshot().workbook).toBe(false);
    store.dispose();
    restored.dispose();
  });

  it("opens a file with a merge of one cell and an empty note, and leaves them out", () => {
    const store = new SheetwriteStore({
      activeSheet: "s",
      sheets: [
        {
          id: "s",
          name: "Data",
          rowCount: 4,
          columns: [{ key: "a", header: "A", width: 80, type: "general" }],
          merges: [
            { r0: 0, c0: 0, r1: 0, c1: 0 },
            { r0: 1, c0: 0, r1: 2, c1: 0 },
          ],
          notes: [
            { addr: { sheet: "s", row: 0, col: 0 }, text: "" },
            { addr: { sheet: "s", row: 1, col: 0 }, text: "kept" },
          ],
        },
      ],
    });

    const [sheet] = store.getWorkbook().sheets;
    expect(sheet!.merges).toEqual([{ r0: 1, c0: 0, r1: 2, c1: 0 }]);
    expect(sheet!.notes!.map(({ text }) => text)).toEqual(["kept"]);
  });

  it("opens texts that a person can't type, keeps them, and brings them back with undo", () => {
    const long = "x".repeat(40_000);
    const id = "s1 ";
    const row_1 = { sheet: id, start: { row: 1, col: 0 }, end: { row: 1, col: 0 } };
    const name = "A/B: a name of more than 31 characters";
    const source: WorkbookSnapshot = {
      schemaVersion: 1,
      documentId: "old",
      version: 0,
      workbook: { activeSheet: id },
      sheets: [
        {
          id,
          name,
          order: 0,
          rowCount: 5,
          columns: [{ key: "a", header: "A", width: 80, type: "general" }],
          cells: [],
          notes: [{ addr: { sheet: id, row: 1, col: 0 }, text: long }],
          protectedRanges: [{ id: " p", ranges: [row_1], label: `two\nlines ${long}` }],
        },
      ],
    };

    const grid = createGridFromSnapshot(document.createElement("div"), source, {
      protectionResolver: () => "allow",
    });
    const kept = () => {
      const {
        name,
        notes,
        protectedRanges: protected_ranges,
      } = grid.store.getWorkbook().sheets[0]!;
      return structuredClone({ name, notes, protectedRanges: protected_ranges });
    };
    const before = kept();
    expect(before.name).toBe(name);
    expect(before.notes![0]!.text).toBe(long);
    expect(before.protectedRanges![0]!.label).toStartWith("two\nlines");

    const edit = (patch: DocumentOp) => grid.applyTransaction({ patches: [patch] }).status;
    expect(edit({ op: "removeRows", sheet: id, at: 1, count: 1 })).toBe("applied");
    grid.undo();
    expect(kept()).toEqual(before);

    const addr = { sheet: id, row: 2, col: 0 };
    expect(edit({ op: "setNote", addr, text: long })).toBe("rejected");
    const protected_range = before.protectedRanges![0]!;
    expect(
      edit({
        op: "setProtectedRange",
        sheet: id,
        protectedRange: { ...protected_range, id: "new" },
      }),
    ).toBe("rejected");
    expect(kept()).toEqual(before);
    grid.destroy();
  });

  it("mounts without a user change or undo entry and rejects invalid input cleanly", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const grid = createGridFromSnapshot(host, rich_snapshot());
    let changes = 0;
    grid.on("change", () => {
      changes += 1;
    });

    grid.undo();
    expect(grid.store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(5);
    expect(changes).toBe(0);
    grid.destroy();

    const invalid_host = document.createElement("div");
    expect(() =>
      createGridFromSnapshot(invalid_host, { ...rich_snapshot(), schemaVersion: 99 }),
    ).toThrow(PersistenceError);
    expect(invalid_host.childElementCount).toBe(0);
  });

  it("surfaces malformed snapshots as validation errors at public load boundaries", () => {
    const malformed = { ...rich_snapshot(), sheets: [null] };

    let store_error: unknown;
    try {
      SheetwriteStore.fromSnapshot(malformed);
    } catch (error) {
      store_error = error;
    }
    expect(store_error).not.toBeInstanceOf(TypeError);
    expect(store_error).toBeInstanceOf(SnapshotValidationError);
    if (!(store_error instanceof SnapshotValidationError)) {
      throw new Error("store did not expose snapshot validation details");
    }
    expect(store_error.errors).toContainEqual(
      expect.objectContaining({ path: "sheets[0]", code: "invalid-value" }),
    );

    const host = document.createElement("div");
    let grid_error: unknown;
    try {
      createGridFromSnapshot(host, malformed);
    } catch (error) {
      grid_error = error;
    }
    expect(grid_error).not.toBeInstanceOf(TypeError);
    expect(grid_error).toBeInstanceOf(PersistenceError);
    if (!(grid_error instanceof PersistenceError)) {
      throw new Error("grid did not wrap snapshot validation failure");
    }
    expect(grid_error.code).toBe("invalid-snapshot");
    expect(grid_error.cause).toBeInstanceOf(SnapshotValidationError);
    expect(host.childElementCount).toBe(0);
  });
  it("hydrates a million-row snapshot without allocating its rectangle", () => {
    const snapshot: WorkbookSnapshot = {
      schemaVersion: 1,
      workbook: { activeSheet: "large" },
      sheets: [
        {
          id: "large",
          name: "Large",
          order: 0,
          rowCount: 1_000_000,
          columns: Array.from({ length: 6 }, (_, index) => ({
            key: `c${index}`,
            header: `C${index}`,
            width: 80,
            type: "text",
          })),
          cells: [],
        },
      ],
    };

    // Past the dense cell limit, dense storage continues in local pages.
    const local_store = SheetwriteStore.fromSnapshot(snapshot);
    expect(local_store.isPaged("large")).toBe(false);
    expect(local_store.getPagedStats("large").allocatedBytes).toBe(0);
    local_store.dispose();
    const paged_store = SheetwriteStore.fromSnapshot(snapshot, { storage: "paged" });
    expect(paged_store.isPaged("large")).toBe(true);
    expect(paged_store.getPagedStats("large").allocatedBytes).toBe(0);
    paged_store.dispose();

    const host = document.createElement("div");
    const grid = createGridFromSnapshot(host, snapshot, {
      datasourceStorage: { mode: "paged" },
    });
    expect(grid.store.getWorkbook().sheets[0]?.rowCount).toBe(1_000_000);
    grid.destroy();

    let error: unknown;
    try {
      createGridFromSnapshot(document.createElement("div"), snapshot, {
        snapshotResourceLimits: { maxLocalPagedCells: 5_999_999 },
      });
    } catch (cause) {
      error = cause;
    }
    expect(error).toBeInstanceOf(PersistenceError);
    if (!(error instanceof PersistenceError)) {
      throw new Error("dense snapshot resource failure was not typed");
    }
    expect(error.code).toBe("resource-limit");
    expect(error.cause).toBeInstanceOf(SnapshotValidationError);
  });

  it("persists operations through the cancellable in-memory reference adapter", async () => {
    const adapter = new MemoryPersistenceAdapter(rich_snapshot());
    const loaded = await adapter.load("doc-1");
    expect(loaded.documentId).toBe("doc-1");
    await expect(adapter.load("missing")).rejects.toMatchObject({ code: "not-found" });
    await expect(
      adapter.commit({
        documentId: "doc-1",
        baseVersion: 7,
        clientMutationId: "invalid-1",
        operations: [
          {
            op: "set",
            addr: { sheet: "source", row: 99, col: 0 },
            value: { kind: "literal", value: 1 },
          },
        ],
      }),
    ).rejects.toMatchObject({ code: "commit-rejected" });

    const request = {
      documentId: "doc-1",
      baseVersion: 7,
      clientMutationId: "valid-1",
      operations: [
        {
          op: "set" as const,
          addr: { sheet: "source", row: 0, col: 0 },
          value: { kind: "literal" as const, value: 12 },
        },
      ],
    };
    const response = await adapter.commit(request);
    expect(response.status).toBe("applied");
    expect(response).toMatchObject({ version: 8, clientMutationId: "valid-1" });
    expect(await adapter.commit(request)).toMatchObject({
      status: "duplicate",
      version: 8,
      clientMutationId: "valid-1",
    });
    expect(await adapter.commit({ ...request, clientMutationId: "stale" })).toEqual({
      status: "conflict",
      currentVersion: 8,
      operationsSinceBase: [
        { version: 8, operations: request.operations, clientMutationId: "valid-1" },
      ],
    });

    const second_host = document.createElement("div");
    document.body.appendChild(second_host);
    const persisted = await adapter.load("doc-1");
    expect(persisted.version).toBe(8);
    const second = createGridFromSnapshot(second_host, persisted);
    expect(second.store.getCell({ sheet: "source", row: 0, col: 0 }).resolved).toBe(12);
    expect(second.store.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(13);
    second.destroy();
    const controller = new AbortController();
    controller.abort("test cancellation");
    await expect(adapter.load("doc-1", controller.signal)).rejects.toMatchObject({
      code: "aborted",
    });
    await expect(
      adapter.commit({
        documentId: "doc-1",
        baseVersion: 8,
        clientMutationId: "aborted-1",
        operations: [],
        signal: controller.signal,
      }),
    ).rejects.toMatchObject({ code: "aborted" });
  });

  it("persists compact restores as an atomic versioned batch with retry-safe conflict history", async () => {
    const adapter = new MemoryPersistenceAdapter(rich_snapshot());
    const restore = encodeRestoreBlock(
      { sheet: "source", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
      { rowCount: 1, colCount: 1, values: [23] },
    );
    const note = {
      op: "setNote" as const,
      addr: { sheet: "source", row: 0, col: 0 },
      text: "restored",
    };
    const request = {
      documentId: "doc-1",
      baseVersion: 7,
      clientMutationId: "restore-batch",
      operations: [restore, note],
      versionOperationCounts: [1, 1],
    };
    expect(await adapter.commitBatch(request)).toMatchObject({ status: "applied", version: 9 });
    expect(await adapter.commitBatch(request)).toMatchObject({ status: "duplicate", version: 9 });
    const hydrated = SheetwriteStore.fromSnapshot(await adapter.load("doc-1"));
    expect(hydrated.getCell({ sheet: "source", row: 0, col: 0 }).resolved).toBe(23);
    expect(hydrated.getCell({ sheet: "summary", row: 0, col: 0 }).resolved).toBe(24);
    expect(hydrated.exportSnapshot().sheets[0]?.notes).toMatchObject([{ text: "restored" }]);
    hydrated.dispose();
    const conflict = await adapter.commit({
      documentId: "doc-1",
      baseVersion: 7,
      clientMutationId: "stale",
      operations: [],
    });
    expect(conflict).toEqual({
      status: "conflict",
      currentVersion: 9,
      operationsSinceBase: [
        {
          version: 8,
          operations: [restore],
          clientMutationId: "restore-batch",
          batch: { index: 0, count: 2 },
        },
        {
          version: 9,
          operations: [note],
          clientMutationId: "restore-batch",
          batch: { index: 1, count: 2 },
        },
      ],
    });
  });

  it("rejects a malformed compact batch member without publishing earlier members or its mutation ID", async () => {
    const initial = rich_snapshot();
    const adapter = new MemoryPersistenceAdapter(initial);
    const restore = encodeRestoreBlock(
      { sheet: "source", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
      { rowCount: 1, colCount: 1, values: [31] },
    );
    const request = {
      documentId: "doc-1",
      baseVersion: 7,
      clientMutationId: "retry-batch",
      operations: [restore, { ...restore, data: "AAAA" }],
      versionOperationCounts: [1, 1],
    };
    await expect(adapter.commitBatch(request)).rejects.toMatchObject({ code: "commit-rejected" });
    expect(await adapter.load("doc-1")).toEqual(
      await new MemoryPersistenceAdapter(initial).load("doc-1"),
    );
    expect(
      await adapter.commitBatch({
        ...request,
        operations: [
          restore,
          {
            op: "setNote",
            addr: { sheet: "source", row: 0, col: 0 },
            text: "retry succeeded",
          },
        ],
      }),
    ).toMatchObject({ status: "applied", version: 9 });
  });
});
