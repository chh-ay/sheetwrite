import { beforeAll, describe, expect, it } from "bun:test";

import { deflateSync } from "fflate";

import {
  DEFAULT_TRANSACTION_RESOURCE_LIMITS,
  type DocumentValidationError,
  type DocumentValidationResult,
  documentOpTarget,
  type MergeScanStats,
  overlappingMergeIndices,
  recheckSnapshotResources,
  resolveTransactionResourceLimits,
  validateDocumentOperationShape,
  validateTransactionResources,
  validateWorkbookSnapshot,
  WORKBOOK_SCHEMA_VERSION,
} from "../src/document-protocol.js";
import { initSheetwrite } from "../src/grid.js";
import {
  decodeRestoreBlock,
  encodeRestoreBlock,
  MAX_RESTORE_BLOCK_DECODED_BYTES,
} from "../src/restore-block.js";
import { CheckedSnapshot } from "../src/snapshot-check.js";
import { DEFAULT_SNAPSHOT_RESOURCE_LIMITS } from "../src/snapshot-limits.js";
import { SheetwriteStore } from "../src/store.js";
import { filledCellsOf } from "../src/store/filled-cells.js";
import type { DataValidationCondition, DocumentOp, WorkbookSnapshot } from "../src/types.js";
import { makeWorkbook } from "./fixtures.js";

beforeAll(async () => {
  await initSheetwrite();
});

function filled_cells_in(snapshot: WorkbookSnapshot): number {
  return snapshot.sheets.reduce((total, sheet) => total + filledCellsOf(sheet), 0);
}

function rich_snapshot(): WorkbookSnapshot {
  return {
    schemaVersion: WORKBOOK_SCHEMA_VERSION,
    documentId: "doc-1",
    version: 7,
    workbook: {
      activeSheet: "sheet-a",
      namedRanges: [
        {
          name: "Totals",
          range: { sheet: "sheet-a", start: { row: 0, col: 1 }, end: { row: 2, col: 1 } },
        },
      ],
    },
    sheets: [
      {
        id: "sheet-b",
        name: "Lookup",
        order: 1,
        rowCount: 2,
        columns: [{ key: "label", header: "Label", width: 120 }],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 2,
            colCount: 1,
            cells: [
              { rowOffset: 1, colOffset: 0, value: { kind: "literal", value: "later" } },
              { rowOffset: 0, colOffset: 0, value: { kind: "literal", value: "first" } },
            ],
          },
        ],
      },
      {
        id: "sheet-a",
        name: "Main",
        order: 0,
        rowCount: 4,
        columns: [
          { key: "name", header: "Name", width: 160 },
          { key: "amount", header: "Amount", width: 100, visible: false },
        ],
        frozenRows: 1,
        frozenCols: 1,
        rowMeta: [
          [2, { hidden: true }],
          [0, { height: 42 }],
        ],
        merges: [{ r0: 1, c0: 1, r1: 0, c1: 0 }],
        conditionalFormats: [
          {
            range: { sheet: "sheet-a", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
            when: { kind: "greaterThan", value: 10 },
            style: { font: { color: "#ff0000" } },
          },
        ],
        rowGroups: [{ start: 1, end: 3, collapsed: true }],
        cells: [
          {
            startRow: 0,
            startCol: 0,
            rowCount: 4,
            colCount: 2,
            cells: [
              {
                rowOffset: 2,
                colOffset: 1,
                value: { kind: "formula", src: "=Lookup!A1" },
              },
              {
                rowOffset: 1,
                colOffset: 1,
                value: { kind: "formula", src: "=SUM(B1:B1)" },
                style: {
                  numberFormat: { code: "0.00%" },
                  font: { name: "Calibri Light", size: 13.5, bold: true },
                  alignment: {
                    horizontal: "distributed",
                    vertical: "top",
                    rotation: { degrees: -45 },
                    shrinkToFit: true,
                    indent: 1,
                  },
                },
              },
              { rowOffset: 0, colOffset: 0, value: { kind: "literal", value: "title" } },
            ],
          },
        ],
      },
    ],
  };
}

function merge_snapshot(
  merges: NonNullable<WorkbookSnapshot["sheets"][number]["merges"]>,
  row_count: number,
  column_count: number,
): WorkbookSnapshot {
  return {
    schemaVersion: WORKBOOK_SCHEMA_VERSION,
    documentId: "merge-validation",
    workbook: { activeSheet: "s" },
    sheets: [
      {
        id: "s",
        name: "Merges",
        order: 0,
        rowCount: row_count,
        columns: Array.from({ length: column_count }, (_, index) => ({
          key: `c${index}`,
          header: `C${index}`,
          width: 80,
        })),
        merges,
        cells: [],
      },
    ],
  };
}

function with_workbook(patch: Record<string, unknown>): unknown {
  const snapshot = rich_snapshot();
  return { ...snapshot, workbook: { ...snapshot.workbook, ...patch } };
}

function with_first_sheet(patch: Record<string, unknown>): unknown {
  const snapshot = rich_snapshot();
  return {
    ...snapshot,
    sheets: [{ ...snapshot.sheets[0]!, ...patch }, ...snapshot.sheets.slice(1)],
  };
}

function with_first_block(patch: Record<string, unknown>): unknown {
  const snapshot = rich_snapshot();
  const sheet = snapshot.sheets[0]!;
  return {
    ...snapshot,
    sheets: [
      {
        ...sheet,
        cells: [{ ...sheet.cells[0]!, ...patch }, ...sheet.cells.slice(1)],
      },
      ...snapshot.sheets.slice(1),
    ],
  };
}

function with_first_cell(patch: Record<string, unknown>): unknown {
  const snapshot = rich_snapshot();
  const sheet = snapshot.sheets[0]!;
  const block = sheet.cells[0]!;
  return {
    ...snapshot,
    sheets: [
      {
        ...sheet,
        cells: [
          {
            ...block,
            cells: [{ ...block.cells[0]!, ...patch }, ...block.cells.slice(1)],
          },
          ...sheet.cells.slice(1),
        ],
      },
      ...snapshot.sheets.slice(1),
    ],
  };
}

function expect_invalid(
  value: unknown,
  expected: Pick<DocumentValidationError, "path" | "code">,
): DocumentValidationResult {
  let result: DocumentValidationResult | undefined;
  expect(() => {
    result = validateWorkbookSnapshot(value);
  }).not.toThrow();
  if (!result || result.ok) throw new Error("malformed snapshot unexpectedly accepted");
  expect(result.errors).toContainEqual(expect.objectContaining(expected));
  return result;
}

describe("workbook document protocol", () => {
  it("round-trips every authoritative field through JSON", () => {
    const parsed: unknown = JSON.parse(JSON.stringify(rich_snapshot()));
    const result = validateWorkbookSnapshot(parsed);

    expect(result.ok).toBe(true);
    if (!result.ok) throw new Error("snapshot unexpectedly invalid");
    expect(result.value.sheets.map((sheet) => sheet.id)).toEqual(["sheet-a", "sheet-b"]);
    expect(result.value.sheets[0]?.merges).toEqual([{ r0: 0, c0: 0, r1: 1, c1: 1 }]);
    expect(result.value.sheets[0]?.rowMeta?.map(([row]) => row)).toEqual([0, 2]);
    expect(result.value.sheets[0]?.cells[0]?.cells.map((cell) => cell.rowOffset)).toEqual([
      0, 1, 2,
    ]);
    expect(result.value.sheets[0]?.cells[0]?.cells[1]).toMatchObject({
      value: { kind: "formula", src: "=SUM(B1:B1)" },
      style: {
        numberFormat: { code: "0.00%" },
        font: { name: "Calibri Light", size: 13.5, bold: true },
        alignment: {
          horizontal: "distributed",
          vertical: "top",
          rotation: { degrees: -45 },
          shrinkToFit: true,
          indent: 1,
        },
      },
    });
    expect(result.value).not.toHaveProperty("selection");
    expect(result.value).not.toHaveProperty("scrollTop");
    expect(result.value).not.toHaveProperty("zoom");
  });

  it("returns stable structured errors for every top-level trust-boundary value", () => {
    const cyclic: Record<string, unknown> = {};
    cyclic.self = cyclic;
    const inherited = Object.create({ inherited: true }) as Record<string, unknown>;
    inherited.schemaVersion = WORKBOOK_SCHEMA_VERSION;
    const null_prototype = Object.create(null) as Record<string, unknown>;
    null_prototype.schemaVersion = WORKBOOK_SCHEMA_VERSION;
    const hostile_proxy = new Proxy(
      {},
      {
        ownKeys(): never {
          throw new Error("validator trusted proxy reflection");
        },
      },
    );

    const cases: Array<{
      name: string;
      value: unknown;
      path: string;
      code: DocumentValidationError["code"];
    }> = [
      { name: "null", value: null, path: "$", code: "invalid-value" },
      { name: "undefined", value: undefined, path: "$", code: "non-serializable" },
      { name: "string", value: "snapshot", path: "$", code: "invalid-value" },
      { name: "number", value: 1, path: "$", code: "invalid-value" },
      { name: "boolean", value: true, path: "$", code: "invalid-value" },
      { name: "array", value: [], path: "$", code: "invalid-value" },
      { name: "function", value: () => undefined, path: "$", code: "non-serializable" },
      { name: "date", value: new Date(0), path: "$", code: "non-serializable" },
      { name: "map", value: new Map(), path: "$", code: "non-serializable" },
      { name: "set", value: new Set(), path: "$", code: "non-serializable" },
      { name: "typed array", value: new Uint8Array(), path: "$", code: "non-serializable" },
      { name: "cycle", value: cyclic, path: "self", code: "non-serializable" },
      { name: "inherited prototype", value: inherited, path: "$", code: "non-serializable" },
      { name: "null prototype", value: null_prototype, path: "$", code: "non-serializable" },
      { name: "hostile proxy", value: hostile_proxy, path: "$", code: "invalid-value" },
    ];

    for (const test_case of cases) {
      expect_invalid(test_case.value, { path: test_case.path, code: test_case.code });
    }
  });

  it("rejects malformed blocks, cells, ranges, values, and styles at exact paths", () => {
    const conditional_format = {
      range: { sheet: "sheet-b", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
      when: { kind: "greaterThan", value: 0 },
      style: { font: { bold: true } },
    };
    const cell_path = "sheets[0].cells[0].cells[0]";
    const outside_range = (sheet: string, end_row: number) => ({
      sheet,
      start: { row: 0, col: 0 },
      end: { row: end_row, col: 0 },
    });
    const cases: Array<{ value: unknown; path: string; code?: DocumentValidationError["code"] }> = [
      { value: with_first_block({ startRow: 0.5 }), path: "sheets[0].cells[0].startRow" },
      { value: with_first_block({ rowCount: 0 }), path: "sheets[0].cells[0].rowCount" },
      { value: with_first_cell({ rowOffset: "0" }), path: `${cell_path}.rowOffset` },
      { value: with_first_cell({ value: { kind: "unknown" } }), path: `${cell_path}.value.kind` },
      {
        value: with_first_cell({ value: { kind: "formula", src: 1 } }),
        path: `${cell_path}.value.src`,
      },
      {
        value: with_first_cell({
          value: { kind: "ref", target: { sheet: "sheet-b", row: 0, col: 0 } },
        }),
        path: `${cell_path}.value.kind`,
      },
      { value: with_first_cell({ style: 5 }), path: `${cell_path}.style` },
      {
        value: with_first_cell({ style: { font: { bold: "yes" } } }),
        path: `${cell_path}.style.font.bold`,
      },
      {
        value: with_first_cell({ style: { font: { name: "A".repeat(32) } } }),
        path: `${cell_path}.style.font.name`,
      },
      {
        value: with_first_cell({ style: { alignment: { vertical: "middle" } } }),
        path: `${cell_path}.style.alignment.vertical`,
      },
      {
        value: with_first_cell({ style: { alignment: { rotation: { degrees: 91 } } } }),
        path: `${cell_path}.style.alignment.rotation.degrees`,
      },
      {
        value: with_first_cell({ style: { alignment: { shrinkToFit: "yes" } } }),
        path: `${cell_path}.style.alignment.shrinkToFit`,
      },
      {
        value: with_first_cell({ style: { numberFormat: { code: "0".repeat(256) } } }),
        path: `${cell_path}.style.numberFormat.code`,
      },
      {
        value: with_first_cell({ style: { font: { underline: "triple" } } }),
        path: `${cell_path}.style.font.underline`,
      },
      {
        value: with_first_cell({ style: { fill: { pattern: { style: "solid" } } } }),
        path: `${cell_path}.style.fill.pattern.style`,
      },
      {
        value: with_first_cell({
          style: { fill: { gradient: { shape: { angle: 0 }, stops: [] } } },
        }),
        path: `${cell_path}.style.fill.gradient.stops`,
      },
      {
        value: with_first_cell({
          style: { borders: { diagonal: { line: { style: "thin" }, up: "yes" } } },
        }),
        path: `${cell_path}.style.borders.diagonal.up`,
      },
      { value: with_first_sheet({ zoom: 5 }), path: "sheets[0].zoom" },
      { value: with_first_sheet({ split: { x: -1, y: 0 } }), path: "sheets[0].split.x" },
      {
        value: with_first_sheet({ conditionalFormats: [{ ...conditional_format, range: null }] }),
        path: "sheets[0].conditionalFormats[0].range",
      },
      {
        value: with_first_sheet({
          conditionalFormats: [
            {
              ...conditional_format,
              range: { ...conditional_format.range, start: { row: 0.25, col: 0 } },
            },
          ],
        }),
        path: "sheets[0].conditionalFormats[0].range.start.row",
      },
      {
        value: with_workbook({
          namedRanges: [{ name: "Missing", range: outside_range("missing", 0) }],
        }),
        path: "workbook.namedRanges[0].range",
        code: "missing-reference",
      },
      {
        value: with_workbook({
          namedRanges: [{ name: "Outside", range: outside_range("sheet-b", 9) }],
        }),
        path: "workbook.namedRanges[0].range",
        code: "out-of-bounds",
      },
      {
        value: with_first_sheet({ rowMeta: [[0, { height: 0 }]] }),
        path: "sheets[0].rowMeta[0][1].height",
      },
    ];

    for (const test_case of cases) {
      expect_invalid(test_case.value, {
        path: test_case.path,
        code: test_case.code ?? "invalid-value",
      });
    }
  });

  it("rejects every value that is not closed under JSON serialization", () => {
    const accessor = Object.create(Object.prototype) as Record<string, unknown>;
    Object.defineProperty(accessor, "value", {
      enumerable: true,
      get(): never {
        throw new Error("validator invoked an untrusted getter");
      },
    });
    const sparse: unknown[] = [];
    sparse.length = 1;
    const nested_prototype = Object.create({ inherited: true }) as Record<string, unknown>;
    nested_prototype.value = "unsafe";

    const value_path = "sheets[0].cells[0].cells[0].value.value";
    const values: Array<{ value: unknown; path: string }> = [
      { value: Number.NaN, path: `${value_path}` },
      { value: Number.POSITIVE_INFINITY, path: `${value_path}` },
      { value: Number.NEGATIVE_INFINITY, path: `${value_path}` },
      { value: undefined, path: `${value_path}` },
      { value: new Date(0), path: `${value_path}` },
      { value: Symbol("unsafe"), path: `${value_path}` },
      { value: 1n, path: `${value_path}` },
      { value: accessor, path: `${value_path}.value` },
      { value: nested_prototype, path: `${value_path}` },
      { value: sparse, path: `${value_path}[0]` },
    ];

    for (const test_case of values) {
      expect_invalid(with_first_cell({ value: { kind: "literal", value: test_case.value } }), {
        path: test_case.path,
        code: "non-serializable",
      });
    }

    const metadata_values: Array<{ value: unknown; path: string }> = [
      {
        value: with_first_sheet({ rowMeta: [[0, { height: Number.NaN }]] }),
        path: "sheets[0].rowMeta[0][1].height",
      },
      {
        value: with_first_sheet({
          columns: [
            {
              ...rich_snapshot().sheets[0]!.columns[0]!,
              headerStyle: { color: new Date(0) },
            },
          ],
        }),
        path: "sheets[0].columns[0].headerStyle.color",
      },
    ];
    for (const test_case of metadata_values) {
      expect_invalid(test_case.value, { path: test_case.path, code: "non-serializable" });
    }
  });

  it("refuses a workbook that 0.8 saved with one error, which says how to move it", () => {
    const [sheet] = rich_snapshot().sheets;
    const column = { key: "a", header: "A", width: 80, type: "number", cellStyle: { bold: true } };
    const old = { ...rich_snapshot(), schemaVersion: 1, sheets: [{ ...sheet, columns: [column] }] };

    const result = validateWorkbookSnapshot(old);

    if (result.ok) throw new Error("a workbook of 0.8 was accepted");
    expect(result.errors).toHaveLength(1);
    expect(result.errors[0]).toMatchObject({ path: "schemaVersion", code: "unsupported-schema" });
    expect(result.errors[0]!.message).toContain("Save it as an XLSX file");
  });

  it("returns structured errors for invalid identities, bounds, and schemas", () => {
    const future = { ...rich_snapshot(), schemaVersion: 3 };
    const future_result = validateWorkbookSnapshot(future);
    expect(future_result.ok).toBe(false);
    if (future_result.ok) throw new Error("future schema unexpectedly accepted");
    expect(future_result.errors.map((error) => error.code)).toContain("unsupported-schema");

    const invalid = rich_snapshot();
    invalid.sheets[1]!.id = "sheet-a";
    invalid.sheets[0]!.columns.push({
      ...invalid.sheets[0]!.columns[0]!,
      key: invalid.sheets[0]!.columns[0]!.key,
    });
    invalid.sheets[0]!.cells[0]!.cells.push({
      rowOffset: 99,
      colOffset: 0,
      value: { kind: "literal", value: null },
    });

    const result = validateWorkbookSnapshot(invalid);
    expect(result.ok).toBe(false);
    if (result.ok) throw new Error("invalid snapshot unexpectedly accepted");
    expect(new Set(result.errors.map((error) => error.code))).toEqual(
      new Set(["duplicate-id", "out-of-bounds"]),
    );
  });

  it("leaves out each merge that overlaps an earlier one that stays, and names it", () => {
    const merge = (r0: number, r1: number) => ({ r0, c0: 0, r1, c1: 1 });
    // The last one overlaps only A7:B9, which is left out itself.
    const merges = [merge(4, 6), merge(0, 1), merge(6, 8), merge(1, 2), merge(8, 9)];

    const result = validateWorkbookSnapshot(merge_snapshot(merges, 10, 3));

    if (!result.ok) throw new Error(JSON.stringify(result.errors));
    expect(result.value.sheets[0]!.merges).toEqual([merge(4, 6), merge(0, 1), merge(8, 9)]);
    expect(result.repairs).toEqual([
      {
        path: "sheets[0].merges[2]",
        code: "overlapping-merge",
        message: "The merge A7:B9 overlaps an earlier one and is left out",
      },
      {
        path: "sheets[0].merges[3]",
        code: "overlapping-merge",
        message: "The merge A2:B3 overlaps an earlier one and is left out",
      },
    ]);
  });

  it("leaves out a merge on a table, keeps its cells, and names it", () => {
    const beside = { r0: 5, c0: 0, r1: 6, c1: 1 };
    const saved = merge_snapshot([{ r0: 1, c0: 0, r1: 2, c1: 0 }, beside], 10, 3);
    const [sheet] = saved.sheets;
    sheet!.tables = [
      {
        id: "t",
        name: "Sales",
        range: { sheet: sheet!.id, start: { row: 0, col: 0 }, end: { row: 3, col: 0 } },
        columns: [{ id: "c", name: "Amount" }],
        headerRow: false,
        totalsRow: false,
      },
    ];

    const result = validateWorkbookSnapshot(saved);

    if (!result.ok) throw new Error(JSON.stringify(result.errors));
    expect(result.value.sheets[0]).toMatchObject({ merges: [beside], tables: sheet!.tables! });
    expect(result.value.sheets[0]!.cells).toEqual(sheet!.cells);
    expect(result.repairs?.map(({ message }) => message)).toEqual([
      "The merge A2:A3 is on a table and is left out, because cells in a table can't be merged",
    ]);
  });

  it("accepts a kept XLSX part of many megabytes and checks its base64 to the last character", () => {
    const with_part = (data: string): WorkbookSnapshot => {
      const snapshot = rich_snapshot();
      snapshot.workbook.xlsxSource = {
        parts: [
          {
            name: "xl/model/item.data",
            contentType: "application/vnd.openxmlformats-officedocument.model+data",
            method: 0,
            crc32: 0,
            uncompressedSize: (data.length / 4) * 3,
            data,
          },
        ],
        graphs: [],
      };
      return snapshot;
    };
    // An Excel data model part is often tens of megabytes; ten megabytes of base64 here.
    const large = "QUJD".repeat(2_500_000);
    for (const data of [large, `${large}QQ==`, `${large}QUI=`, "", "AB+/"]) {
      expect(validateWorkbookSnapshot(with_part(data)).ok).toBe(true);
    }
    for (const data of [
      `${large}Q===`,
      `${large}====`,
      `${large}QU=I`,
      `${large}QU-_`,
      `${large}QU I`,
      `QU\nI${large}`,
      "AB=C",
    ]) {
      expect_invalid(with_part(data), {
        path: "workbook.xlsxSource.parts[0].data",
        code: "invalid-value",
      });
    }
  });

  it("validates large disjoint merge sets in bounded work and keeps every merge", () => {
    for (const count of [1_000, 4_000, 16_000]) {
      const columns = 128;
      const merges = Array.from({ length: count }, (_, index) => ({
        r0: Math.floor(index / columns),
        c0: index % columns,
        r1: Math.floor(index / columns),
        c1: index % columns,
      })).reverse();
      const result = validateWorkbookSnapshot(
        merge_snapshot(merges, Math.ceil(count / columns), columns),
      );
      expect(result.ok).toBe(true);
      if (!result.ok) throw new Error("disjoint merges unexpectedly rejected");
      expect(result.value.sheets[0]?.merges).toHaveLength(merges.length);
      expect(
        new Set(result.value.sheets[0]?.merges?.map((merge) => JSON.stringify(merge))),
      ).toEqual(new Set(merges.map((merge) => JSON.stringify(merge))));
      // Untrusted snapshots must validate merges in O(n log n), not pairwise.
      const stats: MergeScanStats = { nodeVisits: 0 };
      expect(overlappingMergeIndices(merges, stats).includes(true)).toBe(false);
      expect(stats.nodeVisits).toBeLessThan(count * (Math.ceil(Math.log2(count)) + 1) * 12);
    }
  });

  it("admits large disjoint merge sets on added sheets and rejects a distant overlap", () => {
    const count = 4_000;
    const columns = 128;
    const merges_per_row = columns / 2;
    // Admission requires each merge to cover more than one cell.
    const merges = Array.from({ length: count }, (_, index) => ({
      r0: Math.floor(index / merges_per_row),
      c0: (index % merges_per_row) * 2,
      r1: Math.floor(index / merges_per_row),
      c1: (index % merges_per_row) * 2 + 1,
    }));
    const [source] = merge_snapshot(merges, Math.ceil(count / merges_per_row), columns).sheets;
    if (!source) throw new Error("merge sheet missing");
    const store = new SheetwriteStore(makeWorkbook(1));

    const overlapping = { ...source, id: "overlap", name: "Overlap", order: 1 };
    overlapping.merges = [{ r0: 0, c0: 1, r1: 1, c1: 2 }, ...merges];
    expect(
      store.applyTransaction({ patches: [{ op: "addSheet", sheet: overlapping }] }),
    ).toMatchObject({
      status: "rejected",
    });

    const disjoint = { ...source, id: "added", name: "Added", order: 1 };
    expect(
      store.applyTransaction({ patches: [{ op: "addSheet", sheet: disjoint }] }),
    ).toMatchObject({
      status: "applied",
    });
    store.dispose();
  });

  it("orders canonical identifiers independently of the runtime locale", () => {
    const snapshot = rich_snapshot();
    const ranges = [{ sheet: "sheet-a", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } }];
    const input = {
      ...snapshot,
      sheets: snapshot.sheets.map((sheet) =>
        sheet.id === "sheet-a"
          ? {
              ...sheet,
              protectedRanges: [
                { id: "a", ranges },
                { id: "B", ranges },
              ],
            }
          : sheet,
      ),
    };

    const result = validateWorkbookSnapshot(input);
    expect(result.ok).toBe(true);
    if (!result.ok) throw new Error("snapshot unexpectedly rejected");
    const sheet = result.value.sheets.find((candidate) => candidate.id === "sheet-a");
    expect(sheet?.protectedRanges?.map((protected_range) => protected_range.id)).toEqual([
      "B",
      "a",
    ]);
  });

  it("reports table column overflow as a table limit", () => {
    const snapshot = rich_snapshot();
    const columns = Array.from({ length: 16_385 }, (_, index) => ({ name: `C${index}` }));
    const input = {
      ...snapshot,
      sheets: snapshot.sheets.map((sheet) =>
        sheet.id === "sheet-a" ? { ...sheet, tables: [{ id: "wide", columns }] } : sheet,
      ),
    };

    const result = validateWorkbookSnapshot(input);
    expect(result.ok).toBe(false);
    if (result.ok) throw new Error("wide table unexpectedly accepted");
    expect(result.errors[0]).toMatchObject({
      code: "resource-limit",
      path: expect.stringMatching(/\.tables\[0\]\.columns$/),
    });
  });

  it("validates named range scope, identity, and formula-safe names", () => {
    const scoped = rich_snapshot();
    scoped.workbook.namedRanges!.push({
      name: "Totals",
      scope: "sheet-a",
      range: { sheet: "sheet-a", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
    });
    expect(validateWorkbookSnapshot(scoped).ok).toBe(true);

    scoped.workbook.namedRanges!.push({
      name: "totals",
      scope: "sheet-a",
      range: { sheet: "sheet-a", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
    });
    const duplicate = validateWorkbookSnapshot(scoped);
    expect(duplicate.ok).toBe(false);
    if (duplicate.ok) throw new Error("duplicate named range unexpectedly accepted");
    expect(duplicate.errors.map((error) => error.code)).toContain("duplicate-id");

    const invalid = rich_snapshot();
    invalid.workbook.namedRanges = [
      {
        name: "A1",
        scope: "missing",
        range: { sheet: "sheet-a", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
      },
    ];
    const invalid_result = validateWorkbookSnapshot(invalid);
    expect(invalid_result.ok).toBe(false);
    if (invalid_result.ok) throw new Error("invalid named range unexpectedly accepted");
    expect(new Set(invalid_result.errors.map((error) => error.code))).toEqual(
      new Set(["invalid-value"]),
    );

    // Excel's rule: no cell reference within XFD1048576 and no R1C1 one, so a
    // name past column XFD may end in digits.
    const accepts = (name: string): boolean => {
      const snapshot = rich_snapshot();
      const range = { sheet: "sheet-a", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } };
      snapshot.workbook.namedRanges = [{ name, range }];
      return validateWorkbookSnapshot(snapshot).ok;
    };
    const valid = ["Sales2026", "Revenue2026", "XFE1", "\\Notes", "Q4.Total", "N".repeat(255)];
    expect(valid.filter((name) => !accepts(name))).toEqual([]);
    const refused = ["XFD1", "xfd1048576", "A1", "TRUE", "R", "c", "RC", "R1C1", "N".repeat(256)];
    expect(refused.filter(accepts)).toEqual([]);

    const missing_scope = rich_snapshot();
    missing_scope.workbook.namedRanges![0]!.scope = "missing";
    const missing_scope_result = validateWorkbookSnapshot(missing_scope);
    expect(missing_scope_result.ok).toBe(false);
    if (missing_scope_result.ok) throw new Error("missing scope unexpectedly accepted");
    expect(missing_scope_result.errors.map((error) => error.code)).toContain("missing-reference");
  });

  it("accepts Excel's iteration limits and rejects anything the engine would refuse", () => {
    const boundaries = [
      { iterate: true, maxIterations: 1, maxChange: 0 },
      { iterate: false, maxIterations: 32_767, maxChange: 1e300 },
    ];
    for (const calculation of boundaries) {
      expect(validateWorkbookSnapshot(with_workbook({ calculation })).ok).toBe(true);
      expect(validateDocumentOperationShape({ op: "setCalculation", calculation })).toEqual([]);
    }

    const valid = { iterate: true, maxIterations: 100, maxChange: 0.001 };
    const invalid: Array<[field: string, value: unknown]> = [
      ["iterate", "1"],
      ["iterate", undefined],
      ["maxIterations", 0],
      ["maxIterations", 32_768],
      ["maxIterations", 1.5],
      ["maxIterations", "100"],
      ["maxChange", -0.001],
      ["maxChange", Number.POSITIVE_INFINITY],
      ["maxChange", Number.NaN],
    ];
    for (const [field, value] of invalid) {
      const calculation = { ...valid, [field]: value };
      const snapshot = validateWorkbookSnapshot(with_workbook({ calculation }));
      expect(snapshot.ok).toBe(false);
      if (snapshot.ok) throw new Error(`calculation.${field} = ${String(value)} accepted`);
      expect(snapshot.errors.map((error) => error.path)).toEqual([`workbook.calculation.${field}`]);
      expect(
        validateDocumentOperationShape({ op: "setCalculation", calculation }).map(
          (error) => error.path,
        ),
      ).toEqual([`operation.calculation.${field}`]);
    }
  });

  it("accepts a workbook default font a cell style could name and rejects any other", () => {
    const valid = { fontFamily: "等线", fontSize: (11 * 96) / 72 };
    expect(validateWorkbookSnapshot(with_workbook({ defaultFont: valid })).ok).toBe(true);

    const invalid: Array<[field: string, value: unknown]> = [
      ["fontFamily", undefined],
      ["fontFamily", 'Aptos", serif'],
      ["fontSize", undefined],
      ["fontSize", 0],
      ["fontSize", Number.NaN],
      ["fontSize", "11pt"],
    ];
    for (const [field, value] of invalid) {
      const snapshot = validateWorkbookSnapshot(
        with_workbook({ defaultFont: { ...valid, [field]: value } }),
      );
      if (snapshot.ok) throw new Error(`defaultFont.${field} = ${String(value)} accepted`);
      expect(snapshot.errors.map((error) => error.path)).toEqual([`workbook.defaultFont.${field}`]);
    }
  });

  it("checks a conditional format's stopIfTrue in snapshots and operations alike", () => {
    const format = {
      range: { sheet: "sheet-a", start: { row: 0, col: 1 }, end: { row: 3, col: 1 } },
      when: { kind: "greaterThan", value: 10 },
      style: { font: { color: "#ff0000" } },
      stopIfTrue: "yes",
    };
    const snapshot = validateWorkbookSnapshot(with_first_sheet({ conditionalFormats: [format] }));
    expect(snapshot.ok).toBe(false);
    if (snapshot.ok) throw new Error("a text stopIfTrue was accepted");
    expect(snapshot.errors.map((error) => error.path)).toEqual([
      "sheets[0].conditionalFormats[0].stopIfTrue",
    ]);
    const operation = {
      op: "setSheetMeta",
      sheet: "sheet-a",
      patch: { conditionalFormats: [format] },
    };
    expect(validateDocumentOperationShape(operation).map((error) => error.path)).toEqual([
      "operation.patch.conditionalFormats[0].stopIfTrue",
    ]);
  });

  it("enforces every snapshot resource boundary before normalization", () => {
    const snapshot = rich_snapshot();
    snapshot.documentId = '雪\u0000"\n\ud800';
    const serialized_bytes = new TextEncoder().encode(JSON.stringify(snapshot)).byteLength;
    const filled_cells = filled_cells_in(snapshot);
    const accepted_limits = [
      { maxSheets: 2 },
      { maxRowsPerSheet: 4 },
      { maxColumnsPerSheet: 2 },
      { maxMetadataEntries: 8 },
      { maxSerializedBytes: serialized_bytes },
      { maxFilledCells: filled_cells },
    ] as const;
    for (const resource_limits of accepted_limits) {
      expect(validateWorkbookSnapshot(snapshot, { resourceLimits: resource_limits }).ok).toBe(true);
      const [resource, limit] = Object.entries(resource_limits)[0]!;
      const rejected = validateWorkbookSnapshot(snapshot, {
        resourceLimits: { ...resource_limits, [resource]: limit - 1 },
      });
      expect(rejected.ok).toBe(false);
      if (rejected.ok) throw new Error(`${resource} limit unexpectedly accepted`);
      expect(rejected.errors[0]).toMatchObject({ code: "resource-limit" });
    }

    const columns = Array.from({ length: 6 }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 80,
    }));
    const million_row_snapshot: WorkbookSnapshot = {
      schemaVersion: WORKBOOK_SCHEMA_VERSION,
      workbook: { activeSheet: "paged" },
      sheets: [
        {
          id: "paged",
          name: "Paged",
          order: 0,
          rowCount: DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet,
          columns,
          cells: [],
        },
      ],
    };
    const paged = validateWorkbookSnapshot(million_row_snapshot, { storage: "paged" });
    expect(paged.ok).toBe(true);
    // With all of Excel's columns, a store can't number the places of all its rows.
    const excel_size = structuredClone(million_row_snapshot);
    excel_size.sheets[0]!.columns = Array.from({ length: 16_384 }, (_, index) => ({
      key: `c${index}`,
      header: `C${index}`,
      width: 80,
    }));
    expect(validateWorkbookSnapshot(excel_size, { storage: "paged" }).ok).toBe(true);
    expect(validateWorkbookSnapshot(excel_size).ok).toBe(false);
    for (const storage of ["dense", "paged"] as const) {
      expect(() => SheetwriteStore.fromSnapshot(excel_size, { storage })).toThrow();
    }

    // Empty cells don't count, however many there are.
    const empty = validateWorkbookSnapshot(million_row_snapshot, {
      resourceLimits: { maxFilledCells: 0 },
    });
    expect(empty.ok).toBe(true);

    million_row_snapshot.sheets[0]!.rowCount += 1;
    const excessive_rows = validateWorkbookSnapshot(million_row_snapshot, { storage: "paged" });
    expect(excessive_rows.ok).toBe(false);
    if (excessive_rows.ok) throw new Error("excessive paged rows unexpectedly accepted");
    expect(excessive_rows.errors[0]).toMatchObject({
      path: "sheets[0].rowCount",
      code: "resource-limit",
    });
  });

  it("rechecks a checked snapshot against every limit as a second validation would", () => {
    const accepted = validateWorkbookSnapshot(rich_snapshot());
    if (!accepted.ok) throw new Error("the rich snapshot is invalid");
    const serialized_bytes = new TextEncoder().encode(JSON.stringify(accepted.value)).byteLength;
    const checked = new CheckedSnapshot(accepted.value, serialized_bytes);
    const limits = [
      { maxSheets: 2 },
      { maxRowsPerSheet: 4 },
      { maxColumnsPerSheet: 2 },
      { maxMetadataEntries: 8 },
      { maxSerializedBytes: serialized_bytes },
      { maxFilledCells: filled_cells_in(accepted.value) },
    ] as const;
    for (const resource_limits of limits) {
      const [resource, limit] = Object.entries(resource_limits)[0]!;
      for (const options of [
        { resourceLimits: resource_limits },
        { resourceLimits: { ...resource_limits, [resource]: limit - 1 } },
        {
          storage: "paged" as const,
          resourceLimits: { ...resource_limits, [resource]: limit - 1 },
        },
      ]) {
        const expected = validateWorkbookSnapshot(accepted.value, options);
        const rechecked = recheckSnapshotResources(checked, options);
        expect(rechecked.ok).toBe(expected.ok);
        if (!rechecked.ok && !expected.ok) expect(rechecked.errors).toEqual(expected.errors);
      }
    }
  });

  it("validates typed validation comparisons", () => {
    const comparisons: DataValidationCondition[] = [
      { kind: "number", comparison: { operator: "between", min: 1, max: 3 } },
      { kind: "number", comparison: { operator: "notBetween", min: 1, max: 3 } },
      { kind: "number", comparison: { operator: "equal", value: 2 } },
      { kind: "number", comparison: { operator: "notEqual", value: 2 } },
      { kind: "number", comparison: { operator: "greaterThan", value: 2 } },
      { kind: "number", comparison: { operator: "lessThan", value: 2 } },
      { kind: "number", comparison: { operator: "greaterThanOrEqual", value: 2 } },
      { kind: "number", comparison: { operator: "lessThanOrEqual", value: 2 } },
      { kind: "date", comparison: { operator: "notEqual", value: 45_000 } },
      { kind: "textLength", comparison: { operator: "lessThan", value: 8 } },
    ];
    const accepted = rich_snapshot();
    accepted.sheets[1]!.validationRules = comparisons.map((condition, index) => ({
      id: `comparison-${index}`,
      range: {
        sheet: "sheet-a",
        start: { row: 0, col: 0 },
        end: { row: 3, col: 1 },
      },
      condition,
      policy: "reject",
    }));
    expect(validateWorkbookSnapshot(accepted)).toMatchObject({ ok: true });

    const invalid_conditions: unknown[] = [
      { kind: "number", comparison: { operator: "notBetween", min: 1 } },
      { kind: "number", comparison: { operator: "equal", value: 1, min: 1 } },
      { kind: "number", comparison: { operator: "between", min: 3, max: 1 } },
      { kind: "number", comparison: { operator: "outside", value: 1 } },
      { kind: "textLength", comparison: { operator: "equal", value: 1.5 } },
      { kind: "textLength", comparison: { operator: "between", min: -1, max: 4 } },
    ];
    for (const [index, condition] of invalid_conditions.entries()) {
      const rejected = rich_snapshot();
      rejected.sheets[1]!.validationRules = [
        {
          id: `invalid-comparison-${index}`,
          range: {
            sheet: "sheet-a",
            start: { row: 0, col: 0 },
            end: { row: 0, col: 0 },
          },
          condition: condition as DataValidationCondition,
          policy: "reject",
        },
      ];
      expect(validateWorkbookSnapshot(rejected).ok).toBe(false);
    }

    // Bounds outside a comparison fail rather than leave a rule that takes anything.
    for (const [kind, key] of [
      ["number", "min"],
      ["date", "max"],
      ["textLength", "min"],
    ] as const) {
      const rejected = rich_snapshot();
      rejected.sheets[1]!.validationRules = [
        {
          id: "bare-bound",
          range: { sheet: "sheet-a", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
          condition: { kind, [key]: 1 } as unknown as DataValidationCondition,
          policy: "reject",
        },
      ];
      const result = validateWorkbookSnapshot(rejected);
      if (result.ok) throw new Error(`${kind}.${key} unexpectedly accepted`);
      expect(result.errors).toContainEqual(
        expect.objectContaining({
          code: "invalid-value",
          path: `sheets[1].validationRules[0].condition.${key}`,
        }),
      );
    }
  });

  it("rejects every dimension-bearing metadata shape outside its sheet", () => {
    const snapshot = rich_snapshot();
    const sheet = snapshot.sheets[1]!;
    sheet.frozenRows = sheet.rowCount + 1;
    sheet.frozenCols = sheet.columns.length + 1;
    sheet.rowMeta = [[sheet.rowCount, { hidden: true }]];
    sheet.merges = [{ r0: 0, c0: 0, r1: sheet.rowCount, c1: 0 }];
    sheet.cells = [
      {
        startRow: sheet.rowCount,
        startCol: 0,
        rowCount: 1,
        colCount: 1,
        cells: [],
      },
    ];
    sheet.validationRules = [
      {
        id: "outside",
        range: {
          sheet: sheet.id,
          start: { row: 0, col: 0 },
          end: { row: sheet.rowCount, col: 0 },
        },
        condition: { kind: "number", comparison: { operator: "greaterThanOrEqual", value: 0 } },
        policy: "reject",
      },
    ];
    sheet.protectedRanges = [
      {
        id: "outside",
        ranges: [
          {
            sheet: sheet.id,
            start: { row: 0, col: 0 },
            end: { row: 0, col: sheet.columns.length },
          },
        ],
      },
    ];
    sheet.notes = [
      {
        addr: { sheet: sheet.id, row: sheet.rowCount, col: 0 },
        text: "outside",
      },
    ];

    const result = validateWorkbookSnapshot(snapshot);
    expect(result.ok).toBe(false);
    if (result.ok) throw new Error("out-of-bounds metadata unexpectedly accepted");
    expect(result.errors.map((error) => error.path)).toEqual(
      expect.arrayContaining([
        "sheets[1].frozenRows",
        "sheets[1].frozenCols",
        "sheets[1].rowMeta[0][0]",
        "sheets[1].merges[0]",
        "sheets[1].cells[0]",
        "sheets[1].validationRules[0].range",
        "sheets[1].protectedRanges[0].ranges[0]",
        "sheets[1].notes[0].addr",
      ]),
    );
  });

  it("targets emitted operations and keeps their payloads JSON-only", () => {
    const store = new SheetwriteStore(makeWorkbook(3));
    const emitted: DocumentOp[] = [];
    store.on("change", (event) => emitted.push(...event.transaction.patches));
    const result = store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: "saved" },
        },
        { op: "setNote", addr: { sheet: "s1", row: 0, col: 0 }, text: "review" },
        {
          op: "setValidationRule",
          sheet: "s1",
          rule: {
            id: "positive",
            range: {
              sheet: "s1",
              start: { row: 0, col: 1 },
              end: { row: 2, col: 1 },
            },
            condition: { kind: "number", comparison: { operator: "greaterThanOrEqual", value: 0 } },
            policy: "reject",
          },
        },
      ],
    });

    expect(result.status).toBe("applied");
    expect(emitted.map(documentOpTarget)).toEqual(["s1", "s1", "s1"]);
    expect(JSON.parse(JSON.stringify(emitted))).toEqual(emitted);
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("saved");
    expect(store.getWorkbook().sheets[0]!.notes).toEqual([
      { addr: { sheet: "s1", row: 0, col: 0 }, text: "review" },
    ]);
    expect(store.getWorkbook().sheets[0]!.validationRules?.[0]?.id).toBe("positive");
    store.dispose();
  });
});

describe("transaction resource protocol", () => {
  const set_operation = (text: string): DocumentOp => ({
    op: "set",
    addr: { sheet: "s1", row: 0, col: 0 },
    value: { kind: "literal", value: text },
  });
  const json_bytes = (operations: readonly DocumentOp[]): number =>
    new TextEncoder().encode(JSON.stringify(operations)).byteLength;

  it("rejects invalid limit overrides", () => {
    for (const invalid of [-1, 0.5, Number.NaN, Number.POSITIVE_INFINITY]) {
      const invalid_limit = expect.objectContaining({
        code: "invalid-limits",
        operation: "transaction",
      });
      expect(() => resolveTransactionResourceLimits({ maxOperations: invalid })).toThrow(
        invalid_limit,
      );
      expect(() => resolveTransactionResourceLimits({ maxEncodedBytes: invalid })).toThrow(
        invalid_limit,
      );
    }
  });

  it("accepts an exactly 8 MiB long-string payload and rejects one extra byte", () => {
    const empty = [set_operation("")];
    const overhead = json_bytes(empty);
    const exact_text = "x".repeat(DEFAULT_TRANSACTION_RESOURCE_LIMITS.maxEncodedBytes - overhead);
    const exact = [set_operation(exact_text)];
    expect(json_bytes(exact)).toBe(DEFAULT_TRANSACTION_RESOURCE_LIMITS.maxEncodedBytes);

    const accepted = validateTransactionResources(exact);
    expect(accepted).toEqual({
      ok: true,
      operationCount: 1,
      encodedBytes: DEFAULT_TRANSACTION_RESOURCE_LIMITS.maxEncodedBytes,
    });

    const rejected = validateTransactionResources([set_operation(`${exact_text}x`)]);
    expect(rejected.ok).toBe(false);
    if (rejected.ok) throw new Error("limit-plus-one string unexpectedly accepted");
    expect(rejected.issue).toMatchObject({
      resource: "encoded-bytes",
      actual: DEFAULT_TRANSACTION_RESOURCE_LIMITS.maxEncodedBytes + 1,
      max: DEFAULT_TRANSACTION_RESOURCE_LIMITS.maxEncodedBytes,
    });
  });
});

describe("compressed restore operation admission", () => {
  const restore_range = { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } };
  const restored_block = {
    rowCount: 2,
    colCount: 2,
    values: ["résumé", null, 42, true],
    formulas: [[1, "=A1"]] as [number, string][],
    styleTable: [{ font: { bold: true } }],
    styleIds: [0, 0, 0, 0],
  };

  function raw_restore(
    bytes: Uint8Array,
    decoded_bytes = bytes.length,
  ): Extract<DocumentOp, { op: "restoreBlock" }> {
    const compressed = deflateSync(bytes);
    let binary = "";
    for (const byte of compressed) binary += String.fromCharCode(byte);
    return {
      op: "restoreBlock",
      range: restore_range,
      encoding: "deflate-json-v1",
      decodedBytes: decoded_bytes,
      data: btoa(binary),
    };
  }

  it("rejects malformed encoding, byte claims, UTF-8 and decoded block fields", () => {
    const valid = encodeRestoreBlock(restore_range, restored_block);
    const invalid_operations = [
      { ...valid, encoding: "unknown" },
      { ...valid, decodedBytes: valid.decodedBytes - 1 },
      { ...valid, decodedBytes: valid.decodedBytes + 1 },
      { ...valid, decodedBytes: MAX_RESTORE_BLOCK_DECODED_BYTES + 1 },
      { ...valid, data: `${valid.data}\\n` },
      { ...valid, data: "AA==" },
      { ...valid, data: btoa(atob(valid.data).slice(0, -1)) },
      { ...valid, data: btoa(`${atob(valid.data)}\\0`) },
      raw_restore(new Uint8Array([255])),
      raw_restore(new TextEncoder().encode(JSON.stringify({ ...restored_block, values: [1] }))),
      raw_restore(
        new TextEncoder().encode(
          JSON.stringify({ ...restored_block, refs: [[2, { sheet: "s1", row: 0, col: 0 }]] }),
        ),
      ),
      raw_restore(
        new TextEncoder().encode(
          JSON.stringify({
            ...restored_block,
            formulas: [
              [1, "=A1"],
              [1, "=A2"],
            ],
          }),
        ),
      ),
      raw_restore(
        new TextEncoder().encode(JSON.stringify({ rowCount: 4_000_001, colCount: 1, values: [] })),
      ),
      // A block that does not fill its range, and style ids without their table.
      raw_restore(
        new TextEncoder().encode(JSON.stringify({ ...restored_block, rowCount: 1, colCount: 4 })),
      ),
      raw_restore(
        new TextEncoder().encode(JSON.stringify({ ...restored_block, styleTable: undefined })),
      ),
      // Actual expansion past the decoded limit, whatever the byte claim says.
      raw_restore(
        new Uint8Array(MAX_RESTORE_BLOCK_DECODED_BYTES + 1),
        MAX_RESTORE_BLOCK_DECODED_BYTES,
      ),
      raw_restore(new Uint8Array(1024 * 1024), 1),
    ];
    for (const operation of invalid_operations) {
      expect(validateDocumentOperationShape(operation).length).toBeGreaterThan(0);
    }
  });

  it("rejects restore envelope accessors without executing untrusted code", () => {
    const valid = encodeRestoreBlock(restore_range, restored_block);
    for (const field of ["encoding", "decodedBytes", "data"] as const) {
      let reads = 0;
      const operation = Object.defineProperty({ ...valid }, field, {
        enumerable: true,
        get() {
          reads++;
          return valid[field];
        },
      });
      expect(validateDocumentOperationShape(operation).length).toBeGreaterThan(0);
      expect(reads).toBe(0);
    }
  });

  /** A valid restore whose base64 ends in padding, so it has unused bits to set. */
  function padded_restore(): Extract<DocumentOp, { op: "restoreBlock" }> {
    for (let length = 1; ; length++) {
      const operation = encodeRestoreBlock(
        { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 0, col: 0 } },
        { rowCount: 1, colCount: 1, values: ["x".repeat(length)] },
      );
      if (operation.data.endsWith("=")) return operation;
    }
  }

  it("rejects a non-canonical base64 spelling of a valid stream", () => {
    const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const valid = padded_restore();
    const last = valid.data.length - (valid.data.endsWith("==") ? 3 : 2);
    const last_char = valid.data[last] ?? "";
    // The low bits of the last data character are padding; canonical base64 leaves them zero.
    const spelled = `${valid.data.slice(0, last)}${alphabet[alphabet.indexOf(last_char) | 1]}${valid.data.slice(last + 1)}`;
    expect(atob(spelled)).toBe(atob(valid.data));

    expect(validateDocumentOperationShape(valid)).toEqual([]);
    expect(validateDocumentOperationShape({ ...valid, data: spelled }).length).toBeGreaterThan(0);
  });

  it("decodes an encoded restore that went through JSON back to its block", () => {
    const encoded = encodeRestoreBlock(restore_range, restored_block);
    expect(decodeRestoreBlock(JSON.parse(JSON.stringify(encoded)))).toEqual(restored_block);
    expect(documentOpTarget(encoded)).toBe("s1");
  });
});

describe("restore protocol store boundary", () => {
  it("applies packed contents atomically and emits the compact operation rather than decoded payloads", () => {
    const store = new SheetwriteStore(makeWorkbook(3));
    const emitted: DocumentOp[] = [];
    store.on("change", (event) => emitted.push(...event.transaction.patches));
    const operation = encodeRestoreBlock(
      { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 0 } },
      {
        rowCount: 2,
        colCount: 1,
        values: ["restored", 42],
        styleTable: [{ font: { bold: true } }],
        styleIds: [0, 0],
      },
    );
    expect(store.applyTransaction({ patches: [operation] }).status).toBe("applied");
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("restored");
    expect(store.getCell({ sheet: "s1", row: 1, col: 0 }).resolved).toBe(42);
    expect(store.getCell({ sheet: "s1", row: 1, col: 0 }).style).toMatchObject({
      font: { bold: true },
    });
    expect(emitted).toEqual([operation]);

    const rejected = store.applyTransaction({
      patches: [
        {
          op: "set",
          addr: { sheet: "s1", row: 0, col: 0 },
          value: { kind: "literal", value: "must not apply" },
        },
        { ...operation, decodedBytes: operation.decodedBytes - 1 },
      ],
    });
    expect(rejected.status).not.toBe("applied");
    expect(store.getCell({ sheet: "s1", row: 0, col: 0 }).resolved).toBe("restored");
    expect(emitted).toEqual([operation]);
  });
});
