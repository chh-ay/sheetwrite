import { DocumentController } from "../src/document-controller.js";
import { validateWorkbookSnapshot } from "../src/document-protocol.js";
import { SheetwriteStore } from "../src/index.js";
import type { CellAddress, Range } from "../src/types/coordinates.js";
import type { DocumentOp } from "../src/types/document.js";

export const ROWS = 14;
export const COLUMNS = 6;

export const at = (sheet: string, row: number, col: number): CellAddress => ({ sheet, row, col });

export const area = (sheet: string, r0: number, c0: number, r1: number, c1: number): Range => ({
  sheet,
  start: { row: r0, col: c0 },
  end: { row: r1, col: c1 },
});

export const formula = (addr: CellAddress, src: string): DocumentOp => ({
  op: "set",
  addr,
  value: { kind: "formula", src },
});

export const column = (key: string) => ({ key, header: key, width: 80, type: "general" as const });

export const deleteRows = (sheet: string, first: number, count = 1): DocumentOp => ({
  op: "removeRows",
  sheet,
  at: first,
  count,
});

export const deleteColumns = (sheet: string, first: number, count = 1): DocumentOp => ({
  op: "removeColumns",
  sheet,
  at: first,
  count,
});

/** What a workbook can hold around its cells, on lines that the tests delete. */
export const AROUND_THE_CELLS: readonly DocumentOp[] = [
  {
    op: "addTable",
    table: {
      id: "sales",
      name: "Sales",
      range: area("c", 2, 0, 5, 1),
      headerRow: true,
      totalsRow: false,
      columns: [
        { id: "item", name: "Item" },
        { id: "qty", name: "Qty" },
      ],
    },
  },
  { op: "setNamedRange", namedRange: { name: "Rate", range: area("a", 3, 1, 3, 1) } },
  { op: "setNamedRange", namedRange: { name: "Block", range: area("b", 2, 1, 6, 3) } },
  { op: "setNamedRange", namedRange: { name: "Total", formula: "=SUM(One!$A$2:$A$9)" } },
  { op: "setNote", addr: at("a", 4, 2), text: "a note" },
  { op: "setNote", addr: at("b", 6, 1), text: "shown", visible: true },
  { op: "addMerge", sheet: "a", merge: { r0: 8, c0: 3, r1: 10, c1: 4 } },
  { op: "setRowMeta", sheet: "a", row: 5, meta: { height: 40 } },
  { op: "setRowMeta", sheet: "b", row: 3, meta: { hidden: true } },
  {
    op: "setHyperlink",
    sheet: "b",
    hyperlink: {
      id: "link",
      ranges: [area("b", 1, 0, 1, 0)],
      target: { kind: "internal", range: area("a", 6, 0, 7, 2) },
    },
  },
  {
    op: "setProtectedRange",
    sheet: "a",
    protectedRange: { id: "locked", ranges: [area("a", 2, 0, 4, 1)], label: "Locked" },
  },
  {
    op: "setValidationRule",
    sheet: "a",
    rule: {
      id: "whole",
      range: area("a", 1, 2, 9, 2),
      condition: { kind: "custom", formula: "=C2>$B$4" },
      policy: "reject",
    },
  },
  {
    op: "setSheetMeta",
    sheet: "a",
    patch: {
      frozenRows: 2,
      conditionalFormats: [
        {
          range: area("a", 3, 0, 8, 1),
          when: { kind: "formula", source: "=A4>$B$9" },
          style: { bold: true },
        },
      ],
    },
  },
];

export function openDocument(max_operations?: number) {
  const refusals: string[] = [];
  const limits = max_operations
    ? { transactionResourceLimits: { maxOperations: max_operations, maxEncodedBytes: 1_000_000 } }
    : {};
  const store = new SheetwriteStore(
    {
      activeSheet: "a",
      sheets: [
        ["a", "One"],
        ["b", "Two"],
        ["c", "Three"],
      ].map(([id, name]) => ({
        id: id!,
        name: name!,
        rowCount: ROWS,
        columns: Array.from({ length: COLUMNS }, (_, index) => column(`${id}${index}`)),
      })),
    },
    undefined,
    // The user may change the protected cells, so that they can be deleted too.
    {
      protectionResolver: () => "allow",
      ...limits,
    },
  );

  const controller = new DocumentController({
    store,
    readOnly: () => false,
    epoch: () => 0,
    materializeVirtualColumns: (patches) => patches,
    onMutationRejected: (issues) => refusals.push(...issues.map((issue) => issue.message)),
    onHistoryApplied: () => {},
    ...limits,
  });

  const edit = (...operations: DocumentOp[]) => controller.commit(operations, "api").status;

  const text = (addr: CellAddress) => store.getFormula(addr);

  return { store, controller, edit, text, refusals };
}

/** Everything the document saves, and the value of every cell; throws when it can't be saved. */
export function documentState(store: SheetwriteStore): string[] {
  const snapshot = store.exportSnapshot();
  const checked = validateWorkbookSnapshot(snapshot);
  if (!checked.ok) throw new Error(`Can't be saved: ${JSON.stringify(checked.errors)}`);

  // Undo adds a lost item at the end of its list, where its place means nothing.
  const line = (value: unknown) => JSON.stringify(value);
  const lines = (label: string, list: readonly unknown[] | undefined) =>
    (list ?? []).map((item) => `${label} ${line(item)}`).sort();

  const lists = ["merges", "notes", "hyperlinks", "validationRules", "protectedRanges"] as const;

  return [
    ...lines("name", snapshot.workbook.namedRanges),
    ...snapshot.sheets.flatMap((sheet) => {
      const rest: Record<string, unknown> = { ...sheet };
      for (const key of [...lists, "cells", "rowMeta"]) delete rest[key];

      const values = Array.from({ length: sheet.rowCount * sheet.columns.length }, (_, index) => {
        const col = index % sheet.columns.length;
        const addr = at(sheet.id, Math.floor(index / sheet.columns.length), col);

        return `${line(addr)} ${store.getCell(addr).resolved}`;
      });

      return [
        `${sheet.id} ${line(rest)}`,
        ...lists.flatMap((key) => lines(`${sheet.id} ${key}`, sheet[key])),
        ...lines(`${sheet.id} row`, sheet.rowMeta),
        ...lines(`${sheet.id} cell`, sheet.cells),
        ...values,
      ];
    }),
  ];
}
