import type {
  CellScalar,
  CellValue,
  Column,
  ConditionalFormatRule,
  DocumentOp,
  Grid,
  HighlightRange,
  Range,
  Theme,
  WorkbookSnapshot,
  Workbook,
} from "@sheetwrite/core";
import { HistoryArchive, MemoryHistoryStorage } from "@sheetwrite/core/history";

/** The shop on Monday: stems in a bunch, what the shop pays, its price, and how many are there. */
const FLOWERS: readonly (readonly [
  name: string,
  stems: number,
  cost: number,
  price: number,
  stock: number,
])[] = [
  ["Roses", 12, 11, 24, 18],
  ["Tulips", 10, 4, 9, 40],
  ["Sunflowers", 5, 5.5, 12, 16],
  ["Lavender", 20, 3, 7.5, 25],
  ["Daisies", 15, 2.5, 6, 30],
  ["Lilies", 6, 8, 18, 12],
  ["Peonies", 8, 13, 28, 10],
  ["Poppies", 10, 3.5, 8, 22],
];
export const names = FLOWERS.map(([name]) => name);
const COUNT = FLOWERS.length;

const SHEET = "prices";
const [NAME, STEMS, COST, PRICE, EARN, STOCK, WORTH] = [0, 1, 2, 3, 4, 5, 6];

const area = (first: number, last: number, col: number, lastCol = col): Range => ({
  sheet: SHEET,
  start: { row: first, col },
  end: { row: last, col: lastCol },
});
export const PRICES = area(0, COUNT - 1, PRICE);
export const firstPrice = { sheet: SHEET, ...PRICES.start };

const money = { numberFormat: "$#,##0.00" };
/** The widths are proportions: the columns fill the sheet. */
const columns: Column[] = [
  { key: "name", header: "Flower", width: 220 },
  { key: "stems", header: "Stems in a bunch", width: 130 },
  { key: "cost", header: "We pay", width: 120, ...money },
  { key: "price", header: "Price", width: 130, ...money },
  { key: "earn", header: "We earn", width: 130, ...money },
  { key: "stock", header: "In stock", width: 120 },
  { key: "worth", header: "Worth", width: 150, ...money },
];
/** The columns that a small screen leaves out, the first one first. */
export const leaving = [STEMS, WORTH, COST];

const isAmount = (id: string, col: number, helpText: string) => ({
  id,
  range: area(0, COUNT - 1, col),
  condition: {
    kind: "number" as const,
    comparison: { operator: "greaterThanOrEqual" as const, value: 0 },
  },
  policy: "reject" as const,
  helpText,
});

export const workbook: Workbook = {
  activeSheet: SHEET,
  sheets: [
    {
      id: SHEET,
      name: "Prices",
      rowCount: COUNT + 1,
      columns,
      validationRules: [
        isAmount("cost", COST, "Write what the shop pays as a number, such as 11."),
        isAmount("price", PRICE, "Write the price as a number, such as 26."),
        isAmount("stock", STOCK, "Write how many bunches there are, such as 18."),
      ],
    },
  ],
};

/** Each grid keeps its columns' widths in the workbook it was given. */
export const pastWorkbook = structuredClone(workbook);

const formula = (src: string): CellValue => ({ kind: "formula", src });
const cells = (each: (flower: (typeof FLOWERS)[number], row: number) => CellValue | CellScalar) =>
  FLOWERS.map((flower, i) => each(flower, i + 1));

/** The sheet as it was on Monday. */
export const data = {
  rowCount: COUNT + 1,
  columns: {
    name: [...names, "All"],
    stems: [...cells(([, stems]) => stems), null],
    cost: [...cells(([, , cost]) => cost), null],
    price: [...cells(([, , , price]) => price), null],
    earn: [...cells((_, row) => formula(`=D${row}-C${row}`)), null],
    stock: [...cells(([, , , , stock]) => stock), formula(`=SUM(F1:F${COUNT})`)],
    worth: [...cells((_, row) => formula(`=D${row}*F${row}`)), formula(`=SUM(G1:G${COUNT})`)],
  },
};

/** The sheet's colours: rules, so that they are no part of what a version brings back. */
export function colors(isDark: boolean): DocumentOp[] {
  const always = { kind: "formula" as const, source: "=TRUE" };
  const conditionalFormats: ConditionalFormatRule[] = [
    { range: PRICES, when: always, style: { font: { bold: true } } },
    {
      range: area(COUNT, COUNT, NAME, WORTH),
      when: always,
      style: { font: { bold: true }, fill: { solid: isDark ? "#17352a" : "#e3f3ea" } },
    },
    {
      range: area(0, COUNT - 1, EARN),
      when: { kind: "formula", source: "=E1<0" },
      style: {
        font: { bold: true, color: isDark ? "#ff9a85" : "#b3200c" },
        fill: { solid: isDark ? "#3f1e17" : "#ffe1da" },
      },
    },
  ];
  return [{ op: "setSheetMeta", sheet: SHEET, patch: { conditionalFormats } }];
}

const isSmall = matchMedia("(max-width: 43.999rem)").matches;
const isLow = matchMedia("(min-width: 72rem) and (max-height: 54rem)").matches;
const isLarge = matchMedia("(min-width: 120rem) and (min-height: 70rem)").matches;
const rowHeight = isLarge ? 44 : isLow ? 27 : 31;
/** All rows are in sight, and leave room for the flowers. A phone has no room for row numbers. */
export const look = (theme?: Partial<Theme>): Partial<Theme> => ({
  ...theme,
  rowHeight,
  headerHeight: rowHeight,
  ...(isLarge ? { font: String(theme?.font).replace("13px", "16px") } : {}),
  ...(isSmall ? { rowHeaderWidth: 0 } : {}),
});

/** What the picture shows, one number for each flower. */
export interface Shop {
  readonly costs: readonly number[];
  readonly prices: readonly number[];
  readonly stock: readonly number[];
}

export interface Day extends Shop {
  readonly name: string;
  readonly author: string;
  /** The version of the sheet that was saved on this day. */
  readonly version: string;
}

export interface Week {
  readonly archive: HistoryArchive;
  readonly days: readonly Day[];
}

/** What somebody typed on a day: the flower's row, its column, and the new number. */
type Edit = readonly [row: number, col: number, value: number];
const wednesday = FLOWERS.map(([, , , price]) => price)
  .with(0, 26)
  .with(1, 7.5)
  .with(4, 6.5);

const WEEK: readonly { name: string; author: string; edits: readonly Edit[] }[] = [
  { name: "Monday", author: "Ana", edits: [] },
  { name: "Tuesday", author: "Ben", edits: [[0, PRICE, 26]] },
  {
    name: "Wednesday",
    author: "Ana",
    edits: [
      [1, PRICE, 7.5],
      [4, PRICE, 6.5],
    ],
  },
  {
    name: "Thursday",
    author: "Leo",
    edits: wednesday.map((price, row): Edit => [row, PRICE, price / 10]),
  },
  {
    name: "Friday",
    author: "Ben",
    edits: [
      [1, STOCK, 28],
      [2, STOCK, 24],
      [6, STOCK, 14],
    ],
  },
];
/** The days of the picture: the week, and now. */
export const labels: readonly { readonly name: string; readonly author?: string }[] = [
  ...WEEK,
  { name: "Now" },
];
export const NOW = WEEK.length;

const set = ([row, col, value]: Edit): DocumentOp => ({
  op: "set",
  addr: { sheet: SHEET, row, col },
  value: { kind: "literal", value },
});

/** Plays the week: each person's edits reach the sheet and its archive, which saves a version a day. */
export async function openWeek(grid: Grid): Promise<Week> {
  const monday = { ...grid.exportSnapshot(), documentId: SHEET, version: 0 };
  const commits = WEEK.map((day, i) => ({
    ...day,
    time: Date.UTC(2026, 5, 1 + i, 9),
    operations: day.edits.map(set),
  }));
  grid.applyRemoteOperations(commits.flatMap(({ operations }) => operations));

  const archive = await HistoryArchive.open({
    documentId: SHEET,
    storage: new MemoryHistoryStorage(),
  });
  const days: Day[] = [];
  for (const [revision, { name, author, time, operations }] of commits.entries()) {
    if (revision === 0) await archive.initialize(monday, time);
    else {
      const baseRevision = revision - 1;
      const commit = { baseRevision, revision, mutationId: name, authorId: author };
      await archive.record({ ...commit, time, operations });
    }
    const { id } = await archive.saveVersion(name, author, time);
    days.push({ name, author, version: id, ...shopIn(await archive.readVersion(id)) });
  }
  return { archive, days };
}

/** The shop as a saved version has it. */
function shopIn({ sheets }: WorkbookSnapshot): Shop {
  const numbers = new Map<number, number[]>([COST, PRICE, STOCK].map((col) => [col, []]));
  for (const { startRow, startCol, cells: stored } of sheets[0]?.cells ?? []) {
    for (const { rowOffset, colOffset, value } of stored) {
      const row = startRow + rowOffset;
      const column = numbers.get(startCol + colOffset);
      if (column && row < COUNT && value.kind === "literal") column[row] = Number(value.value);
    }
  }
  const column = (col: number) => numbers.get(col) ?? [];
  return { costs: column(COST), prices: column(PRICE), stock: column(STOCK) };
}

/** The shop as the sheet has it now. */
export function shopNow({ store }: Grid): Shop {
  const column = (col: number) =>
    names.map((_, row) => Number(store.getCell({ sheet: SHEET, row, col }).resolved));
  return { costs: column(COST), prices: column(PRICE), stock: column(STOCK) };
}

/** Writes a day's numbers into the sheet that shows the past. */
export const numbersOf = ({ prices, stock }: Shop): DocumentOp[] =>
  names.flatMap((_, row) => [
    set([row, PRICE, prices[row] ?? 0]),
    set([row, STOCK, stock[row] ?? 0]),
  ]);

export const inDollars = (amount: number) => `$${amount.toFixed(2)}`;

interface Change {
  readonly cell: HighlightRange;
  readonly text: string;
}

/** What is different from the day before. */
export function changes(shop: Shop, before: Shop | undefined): readonly Change[] {
  if (before === undefined) return [];
  return names.flatMap((name, row) => {
    const [oldPrice = 0, price = 0] = [before.prices[row], shop.prices[row]];
    const [oldStock = 0, stock = 0] = [before.stock[row], shop.stock[row]];
    const found: Change[] = [];
    if (price !== oldPrice) {
      const text = `${name} from ${inDollars(oldPrice)} to ${inDollars(price)}`;
      found.push({ cell: area(row, row, PRICE), text });
    }
    if (stock !== oldStock) {
      const text = `${name}: ${oldStock} to ${stock} bunches`;
      found.push({ cell: area(row, row, STOCK), text });
    }
    return found;
  });
}

const isSame = (a: readonly number[], b: readonly number[]) =>
  a.every((value, i) => value === b[i]);

/** The day whose prices the button brings back: the shown one, or the last one with other prices. */
export function dayToBringBack(days: readonly Day[], at: number, now: Shop): Day | undefined {
  const shown = days[at];
  if (at === 0 || shown === undefined || !isSame(shown.prices, now.prices)) {
    return at === 0 ? undefined : shown;
  }
  return days.slice(0, at).findLast(({ prices }) => !isSame(prices, shown.prices));
}

/** The sentence under the days. */
export function says(days: readonly Day[], at: number, now: Shop): string {
  const shown = days[at];
  if (shown !== undefined) {
    const [first, ...others] = changes(shown, days[at - 1]);
    if (first === undefined) return "The week begins.";
    return `${first.text}${others.length > 0 ? `, and ${others.length} more` : ""}.`;
  }
  const tooLow = now.prices.filter((price, i) => price < (now.costs[i] ?? 0)).length;
  if (tooLow === COUNT) return "Every bunch costs less than the shop pays.";
  if (tooLow > 0) return `${tooLow} of ${COUNT} bunches cost less than the shop pays.`;
  const back = days.find(({ prices }) => isSame(prices, now.prices));
  if (back === undefined) return "No bunch costs less than the shop pays.";
  const stayed = isSame(days.at(-1)?.stock ?? [], now.stock);
  return `${back.name}'s prices are back${stayed ? ", and Friday's new stock stayed" : ""}.`;
}
