import { beforeAll, describe, expect, it } from "bun:test";

import {
  fromXlsxWorkbook,
  initSheetwrite,
  type PivotDefinition,
  type SheetSnapshot,
  SheetwriteStore,
  toXlsxWorkbook,
  toXlsxWorkbookStream,
  type WorkbookSnapshot,
  type WorkbookTable,
  type XlsxWorkbookWarning,
} from "@sheetwrite/core";

import { xlsxAddon } from "../src/addon.js";
import {
  book,
  cellsOf,
  collectWarnings,
  columns,
  formula,
  type GridCell,
  range,
  sheet,
  withoutSidecar,
} from "./workbook-fixtures.js";

beforeAll(async () => {
  await initSheetwrite({ addons: [xlsxAddon()] });
});

const sales: WorkbookTable = {
  id: "sales",
  name: "Sales",
  range: range("s", 0, 0, 1, 1),
  columns: [
    { id: "region", name: "Region" },
    { id: "amount", name: "Amount" },
  ],
  headerRow: true,
  totalsRow: false,
};
const pivot: PivotDefinition = {
  id: "p",
  name: "PivotTable1",
  source: { table: "sales" },
  anchor: { row: 0, col: 0 },
  rows: [0],
  columns: [],
  values: [{ field: 1, aggregation: "SUM" }],
};
const ROWS: GridCell[][] = [
  ["Region", "Amount", "beside"],
  ["North", 5],
];

/** What the row below the header holds once the table's only row is deleted. */
const below: Record<string, { rows: GridCell[][]; extra?: Partial<SheetSnapshot>; free?: true }> = {
  nothing: { rows: [...ROWS, [], [null, null, "far"]], free: true },
  "a value": { rows: [...ROWS, [null, "below"]] },
  "a totals row": {
    rows: [...ROWS, ["Total", 7]],
    extra: { tables: [{ ...sales, range: range("s", 0, 0, 2, 1), totalsRow: true }] },
  },
  "a merged cell": { rows: ROWS, extra: { merges: [{ r0: 2, c0: 1, r1: 3, c1: 1 }] } },
  "a pivot table": {
    rows: ROWS,
    extra: { pivots: [{ ...pivot, id: "q", name: "PivotTable2", anchor: { row: 2, col: 0 } }] },
  },
};

/** What decides how much of a workbook core hands to the writer as a snapshot. */
const contents: Record<
  string,
  {
    data?: Partial<SheetSnapshot>;
    report?: Partial<SheetSnapshot>;
    workbook?: Partial<WorkbookSnapshot["workbook"]>;
  }
> = {
  "nothing else": {},
  "locked cells": {
    data: { protectedRanges: [{ id: "lock", ranges: [range("s", 0, 0, 19, 2)] }] },
  },
  "a pivot table": { report: { pivots: [pivot] } },
  "a chart": {
    report: {
      charts: [
        {
          id: "chart",
          kind: "column",
          anchor: { row: 4, col: 1, offsetX: 0, offsetY: 0, width: 400, height: 240 },
          series: [{ values: range("o", 1, 1, 2, 1), categories: range("o", 1, 0, 2, 0) }],
        },
      ],
    },
  },
  "a data model": {
    workbook: {
      dataModel: {
        relationships: [],
        measures: [{ id: "m", name: "Sold", table: "sales", formula: "=SUM(Sales[Amount])" }],
      },
    },
  },
  "a saved query": {
    workbook: {
      queries: [
        {
          id: "feed",
          name: "Feed",
          source: {
            kind: "host",
            sourceId: "feed",
            columns: [{ id: "city", name: "City", type: "text" }],
          },
          steps: [],
        },
      ],
    },
  },
};

const ways: Record<string, (store: SheetwriteStore, options: Told) => Promise<Uint8Array>> = {
  "the live workbook": toXlsxWorkbook,
  "its snapshot": (store, options) => toXlsxWorkbook(store.exportSnapshot(), options),
  "a stream": async (store, options) =>
    new Uint8Array(await new Response(toXlsxWorkbookStream(store, options)).arrayBuffer()),
};
interface Told {
  readonly onWarning: (warning: XlsxWorkbookWarning) => void;
}

function workbook_with(content: string, row_below: string): WorkbookSnapshot {
  const { data, report, workbook } = contents[content]!;
  const { rows, extra } = below[row_below]!;
  return book(
    [
      sheet("s", "Data", rows, {
        rowCount: 20,
        columns: columns(3),
        tables: [sales],
        ...data,
        ...extra,
      }),
      sheet(
        "o",
        "Other",
        [
          ["City", "Stock"],
          ["Oslo", 1],
          ["Rome", 2.5],
          [true, formula("=SUM(Goods[Stock])")],
        ],
        {
          rowCount: 20,
          tables: [
            {
              ...sales,
              id: "goods",
              name: "Goods",
              range: range("o", 0, 0, 2, 1),
              columns: [
                { id: "city", name: "City" },
                { id: "stock", name: "Stock" },
              ],
            },
          ],
        },
      ),
      sheet("f", "Formulas", [[formula("=SUM(Sales[Amount])"), "text"], [formula("=1+1")]]),
      sheet("r", "Report", [], { rowCount: 20, columns: columns(4), ...report }),
    ],
    workbook,
  );
}

/** The table's only row is deleted, as by somebody else's edit. */
async function emptied(snapshot: WorkbookSnapshot, is_from_excel: boolean) {
  const opened = is_from_excel
    ? await fromXlsxWorkbook(withoutSidecar(await toXlsxWorkbook(snapshot)))
    : snapshot;
  const store = SheetwriteStore.fromSnapshot(opened);
  const data = opened.sheets[0]!.id;
  const { status } = store.applyTransaction(
    { patches: [{ op: "removeRows", sheet: data, at: 1, count: 1 }] },
    { source: "remote" },
  );
  expect(status).toBe("applied");
  return store;
}

/** Without the sheet that `withoutSidecar` leaves behind. */
const names_of = ({ sheets }: WorkbookSnapshot): string[] =>
  sheets.map(({ name }) => name).filter((name) => !name.startsWith("__sheetwrite"));

/** What only our own metadata keeps whole in a file. */
const objects_of = ({ sheets, workbook }: WorkbookSnapshot) => ({
  pivots: sheets.flatMap(({ pivots }) => pivots?.map(({ name }) => name) ?? []),
  measures: workbook.dataModel?.measures?.map(({ name }) => name) ?? [],
  queries: workbook.queries?.map(({ name }) => name) ?? [],
});
/** Each sheet with its cells. Formulas have no text, because a table that is left out changes it. */
function content_of({ sheets }: WorkbookSnapshot): [string, string][] {
  return sheets.flatMap(({ name }, index) =>
    cellsOf({ sheets } as WorkbookSnapshot, index).map(({ row, col, value }): [string, string] => [
      `${name} ${row},${col}`,
      value.kind === "literal" ? JSON.stringify(value.value) : value.kind,
    ]),
  );
}

describe.each(Object.keys(ways))("saving %s", (way) => {
  describe.each(Object.keys(contents))("with %s", (content) => {
    describe.each([
      ["made here", false],
      ["opened from Excel", true],
    ])("%s", (_origin, is_from_excel) => {
      it.each(Object.keys(below))(
        "keeps every cell, sheet and table when %s is below an emptied table",
        async (row_below) => {
          const store = await emptied(workbook_with(content, row_below), is_from_excel);
          const before = store.exportSnapshot();
          const { warnings, onWarning } = collectWarnings();
          const bytes = await ways[way]!(store, { onWarning });
          store.dispose();

          const is_free = below[row_below]!.free === true;
          const told = warnings.filter(({ message }) => message.includes("The table Sales"));
          // The grid asks before it saves a file that loses something.
          expect(told.map(({ lost }) => lost)).toEqual(is_free ? [] : ["Table: Sales"]);
          expect(objects_of(await fromXlsxWorkbook(bytes))).toEqual(objects_of(before));
          for (const file of [bytes, withoutSidecar(bytes)]) {
            const after = await fromXlsxWorkbook(file);
            expect(names_of(after)).toEqual(names_of(before));
            // A pivot table's result also stands in the cells of a file.
            const cells = new Map(content_of(after));
            expect(content_of(before).map(([place]) => [place, cells.get(place)])).toEqual(
              content_of(before),
            );
            const tables = after.sheets.flatMap((one) => one.tables?.map(({ name }) => name) ?? []);
            expect(tables).toEqual(is_free ? ["Sales", "Goods"] : ["Goods"]);
            expect(after.sheets[0]!.merges ?? []).toEqual(before.sheets[0]!.merges ?? []);
            expect(after.sheets[3]!.charts?.length).toBe(before.sheets[3]!.charts?.length);
          }
        },
      );
    });
  });
});
