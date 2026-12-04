import { beforeAll, describe, expect, it } from "bun:test";

import { initSheetwrite } from "../src/grid.js";
import {
  type CellAddress,
  type CellValue,
  type Column,
  type DocumentOp,
  type PivotDefinition,
  type Range,
  type SheetSnapshot,
} from "../src/index.js";
import { decodeRestoreBlock, encodeRestoreBlock } from "../src/restore-block.js";
import { type RebaseConflictCode, rebaseDocumentOperations } from "../src/sync-entry.js";

// A conditional-format formula is rewritten by the engine.
beforeAll(async () => {
  await initSheetwrite();
});

const SHEET = "s1";
const OTHER_SHEET = "s2";
const AXES = ["row", "column"] as const;
type Axis = (typeof AXES)[number];
type StructuralKind = "insert" | "delete";

function columns(count: number): Column[] {
  return Array.from({ length: count }, (_, index) => ({
    key: `column-${index}`,
    header: `Column ${index}`,
    width: 100,
    type: "text",
  }));
}

function address(axis: Axis, index: number, sheet = SHEET): CellAddress {
  return axis === "row" ? { sheet, row: index, col: 1 } : { sheet, row: 1, col: index };
}

function range(axis: Axis, start: number, end: number, sheet = SHEET): Range {
  return axis === "row"
    ? { sheet, start: { row: start, col: 1 }, end: { row: end, col: 2 } }
    : { sheet, start: { row: 1, col: start }, end: { row: 2, col: end } };
}

function structure(axis: Axis, kind: StructuralKind, at = 4, count = 2, sheet = SHEET): DocumentOp {
  if (axis === "row") {
    return kind === "insert"
      ? { op: "addRows", sheet, at, count }
      : { op: "removeRows", sheet, at, count };
  }
  return kind === "insert"
    ? { op: "addColumns", sheet, at, columns: columns(count) }
    : { op: "removeColumns", sheet, at, count };
}

function literal(value: string | number = "value"): CellValue {
  return { kind: "literal", value };
}

function snapshot(id = "new-sheet", values: CellValue[] = [literal()]): SheetSnapshot {
  return {
    id,
    name: `Sheet ${id}`,
    order: 2,
    rowCount: 20,
    columns: columns(3),
    cells: [
      {
        startRow: 0,
        startCol: 0,
        rowCount: values.length,
        colCount: 1,
        cells: values.map((value, row_offset) => ({ rowOffset: row_offset, colOffset: 0, value })),
      },
    ],
  };
}

function expect_rebased(
  local: readonly DocumentOp[],
  remote: readonly DocumentOp[],
  expected: readonly DocumentOp[],
): void {
  expect(rebaseDocumentOperations(local, remote)).toEqual({
    status: "rebased",
    operations: expected,
  });
}

/** The rebase returns the local operations unchanged. */
function expect_kept(local: readonly DocumentOp[], remote: readonly DocumentOp[]): void {
  expect_rebased(local, remote, local);
}

function expect_conflict(
  local: readonly DocumentOp[],
  remote: readonly DocumentOp[],
  code: RebaseConflictCode,
  local_operation_index = 0,
  remote_operation_index = 0,
): void {
  const result = rebaseDocumentOperations(local, remote);
  expect(result.status).toBe("conflict");
  if (result.status !== "conflict") throw new Error("Expected a rebase conflict");
  expect(result.conflict).toEqual({
    code,
    localOperationIndex: local_operation_index,
    remoteOperationIndex: remote_operation_index,
    message: expect.any(String),
  });
}

/** Freezes every object reachable from `value`; a write to it throws in strict mode. */
function deep_freeze<T>(value: T): T {
  if (value !== null && typeof value === "object") {
    Object.freeze(value);
    for (const nested of Object.values(value as Record<string, unknown>)) deep_freeze(nested);
  }
  return value;
}

interface PointFactory {
  name: string;
  make(axis: Axis, index: number, sheet?: string): DocumentOp;
}

function point_factories(axis: Axis): PointFactory[] {
  return [
    axis === "row"
      ? {
          name: "setRowMeta",
          make: (_target_axis, index, sheet = SHEET) => ({
            op: "setRowMeta",
            sheet,
            row: index,
            meta: { height: 32 },
          }),
        }
      : {
          name: "setColumn",
          make: (_target_axis, index, sheet = SHEET) => ({
            op: "setColumn",
            sheet,
            col: index,
            patch: { width: 160 },
          }),
        },
  ];
}

interface RangeFactory {
  name: string;
  make(axis: Axis, start: number, end: number, sheet?: string): DocumentOp;
}

const RANGE_FACTORIES: RangeFactory[] = [
  {
    name: "addMerge",
    make: (axis, start, end, sheet = SHEET) => {
      const target = range(axis, start, end, sheet);
      return {
        op: "addMerge",
        sheet,
        merge: {
          r0: target.start.row,
          c0: target.start.col,
          r1: target.end.row,
          c1: target.end.col,
        },
      };
    },
  },
  {
    name: "setValidationRule",
    make: (axis, start, end, sheet = SHEET) => ({
      op: "setValidationRule",
      sheet,
      rule: {
        id: "validation-1",
        range: range(axis, start, end, sheet),
        condition: { kind: "number", min: 0 },
        policy: "reject",
      },
    }),
  },
  {
    name: "setProtectedRange",
    make: (axis, start, end, sheet = SHEET) => ({
      op: "setProtectedRange",
      sheet,
      protectedRange: {
        id: "protection-1",
        range: range(axis, start, end, sheet),
        permissionKey: "edit",
      },
    }),
  },
  {
    name: "setNamedRange",
    make: (axis, start, end, sheet = SHEET) => ({
      op: "setNamedRange",
      namedRange: { name: "Sales", scope: sheet, range: range(axis, start, end, sheet) },
    }),
  },
];

interface SpanFactory {
  name: string;
  make(axis: Axis, at: number, count: number, sheet?: string): DocumentOp;
}

const SPAN_FACTORIES: SpanFactory[] = [
  {
    name: "remove",
    make: (axis, at, count, sheet = SHEET) =>
      axis === "row"
        ? { op: "removeRows", sheet, at, count }
        : { op: "removeColumns", sheet, at, count },
  },
  {
    name: "move",
    make: (axis, at, count, sheet = SHEET) =>
      axis === "row"
        ? { op: "moveRows", sheet, from: at, count, to: 0 }
        : { op: "moveColumns", sheet, from: at, count, to: 0 },
  },
];

for (const axis of AXES) {
  describe(`${axis} structural target matrix`, () => {
    for (const factory of point_factories(axis)) {
      it(`${factory.name} handles insert/delete positions and sheet identity`, () => {
        const insert = structure(axis, "insert");
        expect_kept([factory.make(axis, 2)], [insert]);
        expect_rebased([factory.make(axis, 4)], [insert], [factory.make(axis, 6)]);
        expect_rebased([factory.make(axis, 7)], [insert], [factory.make(axis, 9)]);
        expect_kept([factory.make(axis, 4, OTHER_SHEET)], [insert]);

        const deletion = structure(axis, "delete");
        expect_kept([factory.make(axis, 2)], [deletion]);
        expect_conflict([factory.make(axis, 4)], [deletion], "structural-overlap");
        expect_rebased([factory.make(axis, 7)], [deletion], [factory.make(axis, 5)]);
        expect_kept([factory.make(axis, 3)], [deletion]);
        expect_rebased([factory.make(axis, 6)], [deletion], [factory.make(axis, 4)]);
        expect_kept([factory.make(axis, 4, OTHER_SHEET)], [deletion]);
      });
    }

    for (const factory of RANGE_FACTORIES) {
      it(`${factory.name} handles the complete range relation matrix`, () => {
        const insert = structure(axis, "insert");
        expect_kept([factory.make(axis, 1, 2)], [insert]);
        expect_rebased([factory.make(axis, 4, 5)], [insert], [factory.make(axis, 6, 7)]);
        expect_rebased([factory.make(axis, 7, 8)], [insert], [factory.make(axis, 9, 10)]);
        expect_conflict([factory.make(axis, 3, 6)], [insert], "structural-overlap");
        expect_kept([factory.make(axis, 2, 3)], [insert]);
        expect_kept([factory.make(axis, 3, 6, OTHER_SHEET)], [insert]);

        const deletion = structure(axis, "delete");
        expect_kept([factory.make(axis, 1, 2)], [deletion]);
        expect_rebased([factory.make(axis, 7, 8)], [deletion], [factory.make(axis, 5, 6)]);
        expect_conflict([factory.make(axis, 4, 5)], [deletion], "structural-overlap");
        expect_conflict([factory.make(axis, 3, 4)], [deletion], "structural-overlap");
        expect_conflict([factory.make(axis, 3, 6)], [deletion], "structural-overlap");
        expect_kept([factory.make(axis, 2, 3)], [deletion]);
        expect_rebased([factory.make(axis, 6, 7)], [deletion], [factory.make(axis, 4, 5)]);
        expect_kept([factory.make(axis, 3, 6, OTHER_SHEET)], [deletion]);
      });
    }

    it(`add${axis === "row" ? "Rows" : "Columns"} transforms insertion positions`, () => {
      const make = (at: number, sheet = SHEET): DocumentOp =>
        axis === "row"
          ? { op: "addRows", sheet, at, count: 2 }
          : { op: "addColumns", sheet, at, columns: columns(2) };
      const insert = structure(axis, "insert");
      expect_kept([make(2)], [insert]);
      expect_rebased([make(4)], [insert], [make(6)]);
      expect_rebased([make(7)], [insert], [make(9)]);
      expect_kept([make(4, OTHER_SHEET)], [insert]);

      const deletion = structure(axis, "delete");
      expect_kept([make(2)], [deletion]);
      expect_kept([make(4)], [deletion]);
      expect_rebased([make(5)], [deletion], [make(4)]);
      expect_rebased([make(7)], [deletion], [make(5)]);
      expect_kept([make(4, OTHER_SHEET)], [deletion]);
    });

    for (const factory of SPAN_FACTORIES) {
      it(`${factory.name} ${axis} operations handle the complete span relation matrix`, () => {
        const insert = structure(axis, "insert");
        expect_kept([factory.make(axis, 1, 2)], [insert]);
        expect_rebased([factory.make(axis, 4, 2)], [insert], [factory.make(axis, 6, 2)]);
        expect_rebased([factory.make(axis, 7, 2)], [insert], [factory.make(axis, 9, 2)]);
        expect_conflict([factory.make(axis, 3, 4)], [insert], "structural-overlap");
        expect_kept([factory.make(axis, 3, 4, OTHER_SHEET)], [insert]);

        const deletion = structure(axis, "delete");
        expect_kept([factory.make(axis, 1, 2)], [deletion]);
        expect_rebased([factory.make(axis, 7, 2)], [deletion], [factory.make(axis, 5, 2)]);
        expect_conflict([factory.make(axis, 4, 2)], [deletion], "structural-overlap");
        expect_conflict([factory.make(axis, 3, 2)], [deletion], "structural-overlap");
        expect_conflict([factory.make(axis, 3, 4)], [deletion], "structural-overlap");
        expect_kept([factory.make(axis, 2, 2)], [deletion]);
        expect_rebased([factory.make(axis, 6, 2)], [deletion], [factory.make(axis, 4, 2)]);
        expect_kept([factory.make(axis, 3, 4, OTHER_SHEET)], [deletion]);
      });
    }

    it(`moves the ${axis} destination when the server changes preceding indices`, () => {
      const local: DocumentOp =
        axis === "row"
          ? { op: "moveRows", sheet: SHEET, from: 0, count: 1, to: 7 }
          : { op: "moveColumns", sheet: SHEET, from: 0, count: 1, to: 7 };
      const inserted: DocumentOp =
        axis === "row"
          ? { op: "moveRows", sheet: SHEET, from: 0, count: 1, to: 9 }
          : { op: "moveColumns", sheet: SHEET, from: 0, count: 1, to: 9 };
      const deleted: DocumentOp =
        axis === "row"
          ? { op: "moveRows", sheet: SHEET, from: 0, count: 1, to: 5 }
          : { op: "moveColumns", sheet: SHEET, from: 0, count: 1, to: 5 };
      expect_rebased([local], [structure(axis, "insert")], [inserted]);
      expect_rebased([local], [structure(axis, "delete")], [deleted]);
    });
  });
}

describe("embedded references and formulas", () => {
  const containers = [
    {
      name: "set",
      make: (value: CellValue): DocumentOp => ({
        op: "set",
        addr: { sheet: OTHER_SHEET, row: 0, col: 0 },
        value,
      }),
    },
    {
      name: "setRange sparse cells",
      make: (value: CellValue): DocumentOp => ({
        op: "setRange",
        range: range("row", 0, 0, OTHER_SHEET),
        cells: [{ rowOffset: 0, colOffset: 0, value }],
      }),
    },
    {
      name: "addSheet snapshot cells",
      make: (value: CellValue): DocumentOp => ({ op: "addSheet", sheet: snapshot("new", [value]) }),
    },
  ];

  it("setBlock packed refs shift, preserve other sheets, and reject deletion", () => {
    const make = (target: CellAddress): DocumentOp => ({
      op: "setBlock",
      range: range("row", 0, 0, OTHER_SHEET),
      block: { rowCount: 1, colCount: 1, values: [null], refs: [[0, target]] },
    });
    expect_rebased(
      [make(address("column", 7))],
      [structure("column", "delete")],
      [make(address("column", 5))],
    );
    expect_kept([make(address("column", 4, OTHER_SHEET))], [structure("column", "delete")]);
    expect_conflict(
      [make(address("column", 4))],
      [structure("column", "delete")],
      "structural-overlap",
    );
  });

  it("setBlock rejects packed formulas across structural edits", () => {
    expect_conflict(
      [
        {
          op: "setBlock",
          range: range("row", 0, 0, OTHER_SHEET),
          block: { rowCount: 1, colCount: 1, values: [null], formulas: [[0, "=s1!A1"]] },
        },
      ],
      [structure("row", "insert")],
      "formula-structural",
    );
  });

  it("conflicts every embedded ref container when its target sheet is removed or moved", () => {
    const reference = { kind: "ref", target: address("row", 7) } as const;
    const referencing: DocumentOp[] = [
      ...containers.map((container) => container.make(reference)),
      {
        op: "setBlock",
        range: range("row", 0, 0, OTHER_SHEET),
        block: {
          rowCount: 1,
          colCount: 1,
          values: [null],
          refs: [[0, reference.target]],
        },
      },
    ];
    for (const operation of referencing) {
      expect_conflict([operation], [{ op: "removeSheet", sheet: SHEET }], "sheet-removed");
      expect_conflict(
        [operation],
        [{ op: "moveRows", sheet: SHEET, from: 1, count: 2, to: 5 }],
        "unsupported-structural",
      );
    }
  });
});

describe("metadata, identity, and sheet lifecycle", () => {
  it("setSheetMeta conflicts on the structurally changed sheet and passes on another sheet", () => {
    const same: DocumentOp = {
      op: "setSheetMeta",
      sheet: SHEET,
      patch: { frozenRows: 2 },
    };
    const other: DocumentOp = {
      op: "setSheetMeta",
      sheet: OTHER_SHEET,
      patch: { frozenRows: 2 },
    };
    expect_conflict([same], [structure("row", "insert")], "unsupported-structural");
    expect_kept([other], [structure("row", "insert")]);
  });

  it("rewrites a conditional-format formula with the engine's reference rules", () => {
    const rule = (col: number, source: string): DocumentOp => ({
      op: "setSheetMeta",
      sheet: SHEET,
      patch: {
        conditionalFormats: [
          {
            range: { sheet: SHEET, start: { row: 0, col }, end: { row: 4, col } },
            when: { kind: "formula", source },
            style: {},
          },
        ],
      },
    });

    expect_rebased(
      [rule(2, "=SUM(B:B)+A3")],
      [structure("column", "delete", 0, 1)],
      [rule(1, "=SUM(A:A)+#REF!")],
    );
  });

  it("moves an AutoFilter and its column filters past a concurrent row or column edit", () => {
    const meta = (r0: number, r1: number, c0: number, c1: number, col: number): DocumentOp => ({
      op: "setSheetMeta",
      sheet: SHEET,
      patch: {
        autoFilter: {
          range: { sheet: SHEET, start: { row: r0, col: c0 }, end: { row: r1, col: c1 } },
        },
        filters: [[col, { kind: "nonEmpty" }]],
      },
    });

    expect_rebased(
      [meta(1, 3, 1, 3, 2)],
      [structure("row", "insert", 0, 2)],
      [meta(3, 5, 1, 3, 2)],
    );
    expect_rebased(
      [meta(1, 3, 1, 3, 2)],
      [structure("column", "insert", 0, 1)],
      [meta(1, 3, 2, 4, 3)],
    );
    expect_conflict(
      [meta(1, 3, 1, 3, 2)],
      [structure("row", "insert", 2, 1)],
      "structural-overlap",
    );
  });

  it("keeps sheet lifecycle and stable remove-by-ID operations across structural edits", () => {
    const local: DocumentOp[] = [
      { op: "addSheet", sheet: snapshot("new") },
      { op: "removeSheet", sheet: SHEET },
      { op: "renameSheet", sheet: SHEET, name: "Renamed" },
      { op: "moveSheet", sheet: SHEET, to: 2 },
      { op: "removeValidationRule", sheet: SHEET, id: "validation-1" },
      { op: "removeProtectedRange", sheet: SHEET, id: "protection-1" },
      { op: "removeNamedRange", name: "Sales", scope: SHEET },
    ];
    expect_kept(local, [structure("row", "insert")]);
  });

  it("treats remote row and column moves as conservative conflicts on their sheet", () => {
    const local: DocumentOp = {
      op: "set",
      addr: { sheet: SHEET, row: 8, col: 8 },
      value: literal(),
    };
    expect_conflict(
      [local],
      [{ op: "moveRows", sheet: SHEET, from: 1, count: 2, to: 5 }],
      "unsupported-structural",
    );
    expect_conflict(
      [local],
      [{ op: "moveColumns", sheet: SHEET, from: 1, count: 2, to: 5 }],
      "unsupported-structural",
    );
    expect_kept(
      [{ ...local, addr: { ...local.addr, sheet: OTHER_SHEET } }],
      [{ op: "moveRows", sheet: SHEET, from: 1, count: 2, to: 5 }],
    );
  });

  it("detects duplicate sheet IDs and same-sheet rename/move lifecycle ambiguity", () => {
    expect_conflict(
      [{ op: "addSheet", sheet: snapshot("stable-id") }],
      [{ op: "addSheet", sheet: snapshot("stable-id") }],
      "sheet-lifecycle",
    );
    expect_conflict(
      [{ op: "renameSheet", sheet: SHEET, name: "Offline" }],
      [{ op: "renameSheet", sheet: SHEET, name: "Server" }],
      "sheet-lifecycle",
    );
    expect_conflict(
      [{ op: "moveSheet", sheet: SHEET, to: 2 }],
      [{ op: "moveSheet", sheet: SHEET, to: 3 }],
      "sheet-lifecycle",
    );
    expect_kept(
      [{ op: "renameSheet", sheet: OTHER_SHEET, name: "Offline" }],
      [{ op: "renameSheet", sheet: SHEET, name: "Server" }],
    );
  });

  it("conflicts direct, scoped named-range, and formula work with sheet removal", () => {
    expect_conflict(
      [{ op: "setNote", addr: address("row", 1), text: "note" }],
      [{ op: "removeSheet", sheet: SHEET }],
      "sheet-removed",
    );
    expect_conflict(
      [
        {
          op: "setNamedRange",
          namedRange: {
            name: "Local",
            scope: SHEET,
            range: range("row", 0, 1, OTHER_SHEET),
          },
        },
      ],
      [{ op: "removeSheet", sheet: SHEET }],
      "sheet-removed",
    );
    expect_conflict(
      [
        {
          op: "set",
          addr: address("row", 1, OTHER_SHEET),
          value: { kind: "formula", src: "=s1!A1" },
        },
      ],
      [{ op: "removeSheet", sheet: SHEET }],
      "sheet-removed",
    );
    const sheet_scoped: DocumentOp[] = [
      { op: "setRangeStyle", range: range("row", 0, 2), style: { bold: true } },
      { op: "setRowMeta", sheet: SHEET, row: 2, meta: { height: 24 } },
      { op: "removeNamedRange", name: "Local", scope: SHEET },
    ];
    for (const operation of sheet_scoped) {
      expect_conflict([operation], [{ op: "removeSheet", sheet: SHEET }], "sheet-removed");
    }
    const unrelated: DocumentOp = {
      op: "set",
      addr: address("row", 1, OTHER_SHEET),
      value: literal("unrelated"),
    };
    expect_kept([unrelated], [{ op: "removeSheet", sheet: SHEET }]);
  });

  it("moves an addSheet snapshot pivot's range source and conflicts when an edit crosses it", () => {
    const with_pivot = (start: number, end: number): DocumentOp => {
      const pivot: PivotDefinition = {
        id: "pivot-1",
        name: "Pivot",
        source: { range: range("row", start, end) },
        anchor: { row: 0, col: 0 },
        rows: [0],
        columns: [],
        values: [{ field: 1, aggregation: "SUM" }],
      };
      return { op: "addSheet", sheet: { ...snapshot("new"), pivots: [pivot] } };
    };

    expect_rebased([with_pivot(6, 9)], [structure("row", "insert", 4, 2)], [with_pivot(8, 11)]);
    expect_conflict([with_pivot(6, 9)], [structure("row", "delete", 7, 2)], "structural-overlap");
    expect_conflict([with_pivot(6, 9)], [{ op: "removeSheet", sheet: SHEET }], "sheet-removed");
  });

  it("keeps an addSheet snapshot pivot on its own table across a column edit on another sheet", () => {
    const table_sheet = snapshot("new");
    const local: DocumentOp = {
      op: "addSheet",
      sheet: {
        ...table_sheet,
        tables: [
          {
            id: "own-table",
            name: "Own",
            range: { sheet: "new", start: { row: 0, col: 0 }, end: { row: 4, col: 1 } },
            columns: [
              { id: "key", name: "Key" },
              { id: "amount", name: "Amount" },
            ],
            headerRow: true,
            totalsRow: false,
          },
        ],
        pivots: [
          {
            id: "pivot-1",
            name: "Pivot",
            source: { table: "own-table" },
            anchor: { row: 0, col: 3 },
            rows: [0],
            columns: [],
            values: [{ field: 1, aggregation: "SUM" }],
          },
        ],
      },
    };

    expect_kept([local], [structure("column", "insert", 1, 2)]);
  });

  it("detects overlapping edits for each conflict family, with or without a cell range", () => {
    const pairs: Array<[DocumentOp, DocumentOp]> = [
      [
        { op: "set", addr: address("row", 1), value: literal("local") },
        { op: "setNote", addr: address("row", 1), text: "remote" },
      ],
      [
        {
          op: "setRange",
          range: range("row", 0, 2),
          cells: [{ rowOffset: 0, colOffset: 0, value: literal("local") }],
        },
        { op: "setRangeStyle", range: range("row", 1, 3), style: { italic: true } },
      ],
      [
        { op: "setRangeStyle", range: range("row", 0, 2), style: { bold: true } },
        { op: "clearRange", range: range("row", 1, 3), contents: true },
      ],
      [
        { op: "addMerge", sheet: SHEET, merge: { r0: 0, c0: 0, r1: 2, c1: 2 } },
        { op: "removeMerge", sheet: SHEET, merge: { r0: 1, c0: 1, r1: 3, c1: 3 } },
      ],
      [
        {
          op: "setNamedRange",
          namedRange: { name: "Sales", scope: SHEET, range: range("row", 0, 2) },
        },
        { op: "removeNamedRange", name: "Sales", scope: SHEET },
      ],
      [
        { op: "setColumn", sheet: SHEET, col: 2, patch: { width: 120 } },
        { op: "setColumn", sheet: SHEET, col: 2, patch: { header: "Server" } },
      ],
      [
        { op: "setRowMeta", sheet: SHEET, row: 2, meta: { height: 24 } },
        { op: "setRowMeta", sheet: SHEET, row: 2, meta: { hidden: true } },
      ],
      [
        { op: "removeValidationRule", sheet: SHEET, id: "validation-1" },
        RANGE_FACTORIES[1]!.make("row", 3, 4),
      ],
      [
        { op: "removeProtectedRange", sheet: SHEET, id: "protection-1" },
        RANGE_FACTORIES[2]!.make("row", 3, 4),
      ],
      [
        { op: "removeNamedRange", name: "sales", scope: SHEET },
        RANGE_FACTORIES[3]!.make("row", 3, 4),
      ],
      [
        { op: "setSheetMeta", sheet: SHEET, patch: { frozenRows: 1 } },
        { op: "setSheetMeta", sheet: SHEET, patch: { frozenCols: 1 } },
      ],
    ];
    for (const [local, remote] of pairs) {
      expect_conflict([local], [remote], "overlapping-edit");
    }
  });

  it("allows non-overlapping metadata identities", () => {
    const local: DocumentOp[] = [
      { op: "removeValidationRule", sheet: SHEET, id: "validation-local" },
      { op: "removeProtectedRange", sheet: SHEET, id: "protection-local" },
      { op: "removeNamedRange", name: "Local", scope: SHEET },
      { op: "setSheetMeta", sheet: OTHER_SHEET, patch: { frozenRows: 1 } },
    ];
    const remote: DocumentOp[] = [
      { op: "removeValidationRule", sheet: SHEET, id: "validation-remote" },
      { op: "removeProtectedRange", sheet: SHEET, id: "protection-remote" },
      { op: "removeNamedRange", name: "Remote", scope: SHEET },
      { op: "setSheetMeta", sheet: SHEET, patch: { frozenRows: 1 } },
    ];
    expect_kept(local, remote);
  });
});

describe("server ordering, immutability, and determinism", () => {
  it("applies structural transformations in remote server order", () => {
    const local: DocumentOp[] = [{ op: "set", addr: address("row", 4), value: literal("offline") }];
    const insert = structure("row", "insert", 2, 2);
    const deletion = structure("row", "delete", 5, 2);
    expect_conflict(local, [insert, deletion], "structural-overlap", 0, 1);
    expect_rebased(
      local,
      [deletion, insert],
      [{ op: "set", addr: address("row", 6), value: literal("offline") }],
    );
  });

  it("reports the first conflict by remote order and then local order", () => {
    const local: DocumentOp[] = [
      { op: "set", addr: address("row", 0, OTHER_SHEET), value: literal("safe") },
      { op: "set", addr: address("row", 8), value: { kind: "formula", src: "=A1" } },
      { op: "set", addr: address("row", 4), value: literal("deleted") },
    ];
    const remote: DocumentOp[] = [
      { op: "set", addr: address("row", 10), value: literal("server") },
      structure("row", "delete"),
    ];
    expect_conflict(local, remote, "formula-structural", 1, 1);
  });

  it("does not mutate local or remote arrays or their nested objects", () => {
    const local: DocumentOp[] = [
      {
        op: "setRange",
        range: range("row", 7, 8),
        cells: [
          {
            rowOffset: 0,
            colOffset: 0,
            value: { kind: "ref", target: address("column", 7) },
            style: { bold: true },
          },
        ],
      },
      {
        op: "setBlock",
        range: range("row", 9, 9),
        block: {
          rowCount: 1,
          colCount: 1,
          values: [null],
          refs: [[0, address("column", 8)]],
          styleTable: [{ italic: true }],
          styleIds: [0],
        },
      },
    ];
    const remote: DocumentOp[] = [structure("row", "insert"), structure("column", "insert")];
    const local_before = structuredClone(local);
    const remote_before = structuredClone(remote);

    const result = rebaseDocumentOperations(local, remote);

    expect(result.status).toBe("rebased");
    expect(local).toEqual(local_before);
    expect(remote).toEqual(remote_before);
    if (result.status !== "rebased") throw new Error("Expected successful rebase");
    expect(result.operations[0]).not.toBe(local[0]);
    expect(result.operations[1]).not.toBe(local[1]);
    expect(result.operations).toEqual([
      {
        op: "setRange",
        range: range("row", 9, 10),
        cells: [
          {
            rowOffset: 0,
            colOffset: 0,
            value: { kind: "ref", target: address("column", 9) },
            style: { bold: true },
          },
        ],
      },
      {
        op: "setBlock",
        range: range("row", 11, 11),
        block: {
          rowCount: 1,
          colCount: 1,
          values: [null],
          refs: [[0, address("column", 10)]],
          styleTable: [{ italic: true }],
          styleIds: [0],
        },
      },
    ]);
  });

  it("rebases deeply frozen local and remote operations", () => {
    const local: DocumentOp[] = [
      {
        op: "set",
        addr: address("row", 4),
        value: { kind: "ref", target: address("row", 7) },
        style: { bold: true },
      },
      {
        op: "setRange",
        range: range("row", 7, 8),
        cells: [
          { rowOffset: 0, colOffset: 0, value: literal("frozen"), style: { italic: true } },
          { rowOffset: 2, colOffset: 0, value: { kind: "ref", target: address("row", 3) } },
        ],
      },
    ];
    const remote: DocumentOp[] = [structure("row", "insert", 2, 2)];
    deep_freeze(local);
    deep_freeze(remote);

    const result = rebaseDocumentOperations(local, remote);

    expect(result).toEqual({
      status: "rebased",
      operations: [
        {
          op: "set",
          addr: address("row", 6),
          value: { kind: "ref", target: address("row", 9) },
          style: { bold: true },
        },
        {
          op: "setRange",
          range: range("row", 9, 10),
          cells: [
            { rowOffset: 0, colOffset: 0, value: literal("frozen"), style: { italic: true } },
            { rowOffset: 2, colOffset: 0, value: { kind: "ref", target: address("row", 5) } },
          ],
        },
      ],
    });
  });

  it("copies only what a structural transform rewrites and shares cell payloads", () => {
    const values = Array.from({ length: 4 }, (_, index) => index);
    const plain: DocumentOp = {
      op: "setBlock",
      range: range("row", 6, 7),
      block: { rowCount: 2, colCount: 2, values },
    };
    const referenced: DocumentOp = {
      op: "setBlock",
      range: range("row", 8, 8),
      block: {
        rowCount: 1,
        colCount: 2,
        values: [null, 5],
        refs: [[0, { sheet: SHEET, row: 9, col: 1 }]],
      },
    };
    const cells: DocumentOp = {
      op: "setRange",
      range: range("row", 10, 10),
      cells: [
        { rowOffset: 0, colOffset: 0, value: literal("kept") },
        {
          rowOffset: 0,
          colOffset: 1,
          value: { kind: "ref", target: { sheet: SHEET, row: 12, col: 1 } },
        },
      ],
    };
    const local = deep_freeze([plain, referenced, cells]);
    const before = JSON.stringify(local);

    const result = rebaseDocumentOperations(local, [structure("row", "insert", 4, 2)]);
    if (result.status !== "rebased") throw new Error("Expected a safe structural rebase");
    expect(JSON.stringify(local)).toBe(before);
    const [moved_plain, moved_referenced, moved_cells] = result.operations;
    if (
      moved_plain?.op !== "setBlock" ||
      moved_referenced?.op !== "setBlock" ||
      moved_cells?.op !== "setRange" ||
      plain.op !== "setBlock" ||
      referenced.op !== "setBlock" ||
      cells.op !== "setRange"
    ) {
      throw new Error("Expected the rebased operations in order");
    }

    expect(moved_plain).not.toBe(plain);
    expect(moved_plain.range).toEqual(range("row", 8, 9));
    expect(moved_plain.block).toBe(plain.block);
    expect(moved_referenced.block.values).toBe(referenced.block.values);
    expect(moved_referenced.block.refs).toEqual([[0, { sheet: SHEET, row: 11, col: 1 }]]);
    expect(moved_cells.cells[0]?.value).toBe(cells.cells[0]?.value);
    expect(moved_cells.cells[1]?.value).toEqual({
      kind: "ref",
      target: { sheet: SHEET, row: 14, col: 1 },
    });
    const unmoved = rebaseDocumentOperations(local, [
      { op: "set", addr: { sheet: SHEET, row: 30, col: 1 }, value: literal("remote") },
    ]);
    if (unmoved.status !== "rebased") throw new Error("Expected a safe non-structural rebase");
    expect(unmoved.operations).not.toBe(local);
    expect(unmoved.operations[0]).toBe(plain);
    expect(unmoved.operations[2]).toBe(cells);
  });
});

describe("compressed restore rebasing", () => {
  const target = { sheet: SHEET, start: { row: 8, col: 1 }, end: { row: 8, col: 1 } };
  const block = {
    rowCount: 1,
    colCount: 1,
    values: [null],
    refs: [[0, { sheet: SHEET, row: 9, col: 1 }]] as [number, CellAddress][],
    styleTable: [{ bold: true }],
    styleIds: [0],
  };

  it("composes remote transforms into independent serialized restores and uses the latest refs for later conflicts", () => {
    const local = [
      encodeRestoreBlock(target, block),
      encodeRestoreBlock({ ...target, sheet: OTHER_SHEET }, block),
    ];
    const remote: DocumentOp[] = [
      structure("row", "insert", 4, 2),
      structure("column", "insert", 0, 2),
      structure("row", "delete", 0, 1),
      structure("row", "insert", 0, 3, "unrelated"),
      { op: "renameSheet", sheet: OTHER_SHEET, name: "Renamed" },
      { op: "removeSheet", sheet: "unrelated" },
    ];
    const local_before = JSON.stringify(local);
    const remote_before = JSON.stringify(remote);
    deep_freeze(local);
    deep_freeze(remote);

    const result = rebaseDocumentOperations(local, remote);
    if (result.status !== "rebased") throw new Error("Expected safe multitransform rebase");
    // A durable wire round trip must not depend on the live decoded scope.
    const serialized: DocumentOp[] = JSON.parse(JSON.stringify(result.operations));
    expect(serialized).toHaveLength(2);
    for (const [index, restored] of serialized.entries()) {
      if (restored.op !== "restoreBlock") throw new Error("Expected serialized restore operation");
      expect(restored.encoding).toBe("deflate-json-v1");
      expect(restored.range).toEqual(
        index === 0
          ? {
              sheet: SHEET,
              start: { row: 9, col: 3 },
              end: { row: 9, col: 3 },
            }
          : { ...target, sheet: OTHER_SHEET },
      );
      expect(decodeRestoreBlock(restored)).toEqual({
        ...block,
        refs: [[0, { sheet: SHEET, row: 10, col: 3 }]],
      });
    }

    // Row 10 only contains the reference after all preceding transforms.
    expect_conflict(
      local,
      [...remote, structure("row", "delete", 10, 1)],
      "structural-overlap",
      0,
      remote.length,
    );
    expect(JSON.stringify(local)).toBe(local_before);
    expect(JSON.stringify(remote)).toBe(remote_before);
    // A lifecycle check that decodes the caller's frozen restore before a structural
    // transform must leave re-encoding to the private copy.
    const decoded_first = rebaseDocumentOperations(local, [
      { op: "removeSheet", sheet: "unrelated" },
      structure("row", "insert", 4, 2),
    ]);
    if (decoded_first.status !== "rebased") throw new Error("Expected a safe restore rebase");
    expect(JSON.stringify(local)).toBe(local_before);
  });

  it("keeps conservative formula conflicts and detects restore overlap from either side", () => {
    const formula = encodeRestoreBlock(target, {
      rowCount: 1,
      colCount: 1,
      values: [null],
      formulas: [[0, "=A1"]],
    });
    expect_conflict([formula], [structure("row", "insert")], "formula-structural");
    const restored = encodeRestoreBlock(target, block);
    const edit: DocumentOp = {
      op: "set",
      addr: { sheet: SHEET, row: 8, col: 1 },
      value: literal(),
    };
    expect_conflict([restored], [edit], "overlapping-edit");
    expect_conflict([edit], [restored], "overlapping-edit");
    expect_conflict([restored], [{ op: "removeSheet", sheet: SHEET }], "sheet-removed");
    expect_conflict([restored], [structure("row", "delete", 8, 1)], "structural-overlap");
  });
});

describe("operation sequences", () => {
  const set = (row: number, col: number, value: number): DocumentOp => ({
    op: "set",
    addr: { sheet: SHEET, row, col },
    value: { kind: "literal", value },
  });
  const add_rows = (at: number, count: number): DocumentOp => ({
    op: "addRows",
    sheet: SHEET,
    at,
    count,
  });
  const remove_rows = (at: number, count = 1): DocumentOp => ({
    op: "removeRows",
    sheet: SHEET,
    at,
    count,
  });

  it("reports an edit to a row the server deleted after an earlier local insert", () => {
    // The local insert at 3 moves the original row 3 to index 4; the server deleted that row.
    expect_conflict(
      [add_rows(3, 1), set(8, 0, 1), set(4, 0, 2)],
      [remove_rows(3), remove_rows(0)],
      "structural-overlap",
      2,
      0,
    );
  });

  it("conflicts when a later local edit follows a local insert inside rows the server deleted", () => {
    // The server deleted rows 4-5; the local rows inserted between them survive
    // at row 4, but the deletion no longer maps to one span for the later edit.
    // The rebaser is conservative here and leaves the merge to the host.
    expect_conflict(
      [add_rows(5, 2), set(5, 0, 1)],
      [remove_rows(4, 2)],
      "structural-overlap",
      1,
      0,
    );
    // Without a later operation, the insert alone rebases to the deletion point.
    expect_rebased([add_rows(5, 2)], [remove_rows(4, 2)], [add_rows(4, 2)]);
  });

  it("keeps every rebased edit on the row it targeted", () => {
    // An independent oracle: rows carry identities, each operation's intent is
    // recorded by identity on the client that wrote it, and the server order
    // (remote, then local) is replayed by identity.
    const ROWS = 12;
    let state = 0x2545f491;
    const random = (n: number) => {
      state ^= state << 13;
      state ^= state >>> 17;
      state ^= state << 5;
      return Math.floor(((state >>> 0) / 2 ** 32) * n);
    };
    const sequence = (tag: number): DocumentOp[] =>
      Array.from({ length: 1 + random(3) }, () => {
        const roll = random(10);
        if (roll < 6) return set(random(ROWS - 3), random(3), tag * 1000 + random(1000));
        if (roll < 8) return add_rows(random(ROWS - 3), 1 + random(2));
        return remove_rows(random(ROWS - 4));
      });

    type Rows = { ids: string[]; cells: Map<string, number> };
    type Intent =
      | { kind: "insert"; before: string | null; ids: string[] }
      | { kind: "remove"; id: string }
      | { kind: "set"; id: string; col: number; value: number };
    const literal_of = (operation: DocumentOp) =>
      (operation as { value: { value: number } }).value.value;
    const intents_of = (ops: readonly DocumentOp[], tag: string): Intent[] => {
      const ids = Array.from({ length: ROWS }, (_, row) => `b${row}`);
      let next = 0;
      return ops.map((operation): Intent => {
        if (operation.op === "addRows") {
          const added = Array.from({ length: operation.count }, () => `${tag}${next++}`);
          const before = ids[operation.at] ?? null;
          ids.splice(operation.at, 0, ...added);
          return { kind: "insert", before, ids: added };
        }
        if (operation.op === "removeRows")
          return { kind: "remove", id: ids.splice(operation.at, 1)[0]! };
        if (operation.op !== "set") throw new Error("unexpected operation");
        return {
          kind: "set",
          id: ids[operation.addr.row]!,
          col: operation.addr.col,
          value: literal_of(operation),
        };
      });
    };
    /** Replays intents by identity; false when one targets a row that no longer exists. */
    const replay = (rows: Rows, intents: readonly Intent[]): boolean => {
      for (const intent of intents) {
        if (intent.kind === "insert") {
          let at = intent.before === null ? rows.ids.length : rows.ids.indexOf(intent.before);
          if (at < 0) {
            // The anchor was deleted: insert before the next surviving original row.
            const order = Number(intent.before!.slice(1));
            at = rows.ids.findIndex((id) => id.startsWith("b") && Number(id.slice(1)) > order);
            if (at < 0) at = rows.ids.length;
          }
          rows.ids.splice(at, 0, ...intent.ids);
        } else if (intent.kind === "remove") {
          const at = rows.ids.indexOf(intent.id);
          if (at < 0) return false;
          rows.ids.splice(at, 1);
        } else {
          if (!rows.ids.includes(intent.id)) return false;
          rows.cells.set(`${intent.id}:${intent.col}`, intent.value);
        }
      }
      return true;
    };
    /** Replays operations by index, as the store applies them. */
    const apply = (rows: Rows, ops: readonly DocumentOp[], tag: string) => {
      let next = 0;
      for (const operation of ops) {
        if (operation.op === "addRows") {
          rows.ids.splice(
            operation.at,
            0,
            ...Array.from({ length: operation.count }, () => `${tag}${next++}`),
          );
        } else if (operation.op === "removeRows") {
          rows.ids.splice(operation.at, operation.count);
        } else if (operation.op === "set") {
          rows.cells.set(
            `${rows.ids[operation.addr.row]}:${operation.addr.col}`,
            literal_of(operation),
          );
        }
      }
    };
    /** Row identities and values by position: a write on the wrong inserted row is visible. */
    const view = (rows: Rows) =>
      rows.ids.map((id) => [id, ...[0, 1, 2].map((col) => rows.cells.get(`${id}:${col}`) ?? null)]);
    const base = (): Rows => ({
      ids: Array.from({ length: ROWS }, (_, row) => `b${row}`),
      cells: new Map(),
    });

    let compared = 0;
    for (let trial = 0; trial < 2000; trial++) {
      const local = sequence(1);
      const remote = sequence(2);
      const remote_before = JSON.stringify(remote);
      const result = rebaseDocumentOperations(local, remote);
      // Carrying a remote operation through the local list never edits the caller's copy.
      expect(JSON.stringify(remote)).toBe(remote_before);
      const expected = base();
      expect(replay(expected, intents_of(remote, "r"))).toBe(true);
      const intent_kept = replay(expected, intents_of(local, "l"));
      if (result.status === "conflict") continue;
      // A rebase that succeeds must never drop or redirect a local edit.
      expect({ local, remote, intentKept: intent_kept }).toEqual({
        local,
        remote,
        intentKept: true,
      });
      const server = base();
      apply(server, remote, "r");
      apply(server, result.operations, "l");
      expect({ local, remote, rows: view(server) }).toEqual({
        local,
        remote,
        rows: view(expected),
      });
      compared++;
    }
    expect(compared).toBeGreaterThan(1500);
  });
});
