import type { CellScalar, CellValue, DocumentOp, Grid, Range, Workbook } from "@sheetwrite/core";

/** What a family planned for each thing in October, and what it spent. */
const GROUPS: readonly {
  readonly name: string;
  readonly color: string;
  readonly ink: string;
  readonly items: readonly (readonly [name: string, planned: number, spent: number])[];
}[] = [
  {
    name: "Home",
    color: "#5b8cff",
    ink: "#0c2461",
    items: [
      ["Rent", 1450, 1450],
      ["Power and heating", 140, 162],
      ["Internet", 45, 45],
      ["Repairs", 90, 36],
      ["Furniture", 120, 149],
    ],
  },
  {
    name: "Food",
    color: "#2fcf8e",
    ink: "#053b26",
    items: [
      ["Groceries", 620, 588],
      ["Eating out", 180, 246],
      ["School lunch", 85, 80],
      ["Coffee", 40, 53],
    ],
  },
  {
    name: "Getting around",
    color: "#ffc43d",
    ink: "#4a3300",
    items: [
      ["Fuel", 150, 131],
      ["Train tickets", 95, 95],
      ["Car insurance", 78, 78],
      ["Bicycle", 30, 18],
    ],
  },
  {
    name: "Family",
    color: "#ff7d5c",
    ink: "#4f1406",
    items: [
      ["Clothes", 140, 198],
      ["Sports club", 75, 75],
      ["Doctor", 60, 42],
      ["Presents", 60, 71],
    ],
  },
  {
    name: "Free time",
    color: "#a78bff",
    ink: "#2a1466",
    items: [
      ["Holiday savings", 300, 300],
      ["Cinema", 45, 28],
      ["Books", 30, 41],
      ["Music", 20, 20],
    ],
  },
];

const SHEET = "october";
const [PLANNED, LEFT, BAR] = [1, 3, 4];
export const SPENT = 2;

/** Each group's row, then its items' rows; the month is the last one. */
const groups = GROUPS.map((group, g) => ({
  ...group,
  row: GROUPS.slice(0, g).reduce((sum, { items }) => sum + 1 + items.length, 0),
}));
const MONTH = GROUPS.reduce((sum, { items }) => sum + 1 + items.length, 0);

/** One thing the family pays for, as the sheet has it now. */
export interface Item {
  readonly name: string;
  readonly row: number;
  readonly planned: number;
  readonly spent: number;
}

export interface Group {
  readonly name: string;
  readonly color: string;
  readonly ink: string;
  readonly items: readonly Item[];
}

/** Reads the month from the sheet's cells. */
export function readMonth(grid: Grid): Group[] {
  const amount = (row: number, col: number) =>
    Math.max(0, Number(grid.store.getCell({ sheet: SHEET, row, col }).resolved) || 0);
  return groups.map(({ row: first, items, ...group }) => ({
    ...group,
    items: items.map(([name], i) => {
      const row = first + 1 + i;
      return { name, row, planned: amount(row, PLANNED), spent: amount(row, SPENT) };
    }),
  }));
}

export const cell = (row: number, col: number) => ({ sheet: SHEET, row, col });

const cells = (rows: readonly CellScalar[]): CellValue[] =>
  rows.map((value) =>
    typeof value === "string" && value.startsWith("=")
      ? { kind: "formula", src: value }
      : { kind: "literal", value },
  );
const column = (
  group: (first: number, last: number) => CellScalar,
  item: (item: (typeof GROUPS)[number]["items"][number], row: number) => CellScalar,
  month: CellScalar,
) =>
  cells([
    ...groups.flatMap(({ row, items }) => [
      group(row + 2, row + 1 + items.length),
      ...items.map((each, i) => item(each, row + 2 + i)),
    ]),
    month,
  ]);
const month_sum = (letter: string) => `=${groups.map(({ row }) => letter + (row + 1)).join("+")}`;

export const data = {
  rowCount: MONTH + 1,
  columns: {
    name: cells([
      ...GROUPS.flatMap(({ name, items }) => [name, ...items.map(([item]) => item)]),
      "Month",
    ]),
    planned: column(
      (a, b) => `=SUM(B${a}:B${b})`,
      ([, planned]) => planned,
      month_sum("B"),
    ),
    spent: column(
      (a, b) => `=SUM(C${a}:C${b})`,
      ([, , spent]) => spent,
      month_sum("C"),
    ),
    left: column(
      (a) => `=B${a - 1}-C${a - 1}`,
      (_, row) => `=B${row}-C${row}`,
      month_sum("D"),
    ),
    bar: column(
      () => null,
      (_, row) => `=D${row}`,
      null,
    ),
  },
};

/** The sheet. A phone has no room for the bars. */
export function workbook(is_phone: boolean): Workbook {
  return {
    activeSheet: SHEET,
    sheets: [
      {
        id: SHEET,
        name: "October",
        rowCount: MONTH + 1,
        columns: [
          { key: "name", header: "October", width: is_phone ? 140 : 190 },
          { key: "planned", header: "Planned", width: is_phone ? 74 : 96, numberFormat: "$#,##0" },
          { key: "spent", header: "Spent", width: is_phone ? 74 : 96, numberFormat: "$#,##0" },
          {
            key: "left",
            header: "Left",
            width: is_phone ? 66 : 76,
            numberFormat: "$#,##0;-$#,##0;–",
          },
          { key: "bar", header: " ", width: 114, visible: !is_phone },
        ],
      },
    ],
  };
}

const area = (from: number, to: number, first: number, last = first): Range => ({
  sheet: SHEET,
  start: { row: from, col: first },
  end: { row: to, col: last },
});

/** The groups' colours, and what is over the plan in red. */
export function colors(is_dark: boolean): DocumentOp[] {
  const items = (col: number) =>
    groups.map(({ row, items: each }) => area(row + 1, row + each.length, col));
  const over = (col: number) => {
    const [range = area(0, 0, col), ...ranges] = items(col);
    return { range, ranges };
  };
  return [
    ...groups.map(({ row, color, ink }): DocumentOp => ({
      op: "setRangeStyle",
      range: area(row, row, 0, BAR),
      style: { font: { bold: true, color: ink }, fill: { solid: color } },
    })),
    ...items(0).map((range): DocumentOp => ({
      op: "setRangeStyle",
      range,
      style: { alignment: { horizontal: "left", indent: 1 } },
    })),
    {
      op: "setRangeStyle",
      range: area(MONTH, MONTH, 0, BAR),
      style: { font: { bold: true } },
    },
    {
      op: "setSheetMeta",
      sheet: SHEET,
      patch: {
        conditionalFormats: [
          {
            ...over(BAR),
            when: {
              kind: "dataBar",
              min: { type: "autoMin" },
              max: { type: "autoMax" },
              color: "#35c48a",
              negativeColor: "#f0624a",
              axisColor: is_dark ? "#8a938d" : "#525753",
              gradient: false,
              showValue: false,
            },
            style: {},
          },
          {
            ...over(LEFT),
            when: { kind: "lessThan", value: 0 },
            style: { font: { bold: true, color: is_dark ? "#ff9d88" : "#b3200c" } },
          },
        ],
      },
    },
  ];
}
