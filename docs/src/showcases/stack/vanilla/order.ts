import {
  type CellScalar,
  type CellValue,
  type DocumentOp,
  type Grid,
  parseCellEntry,
  type Range,
  type Style,
  type Workbook,
} from "@sheetwrite/core";

/** What the furniture maker sells. */
const PRICES = [
  ["Oak table", 640],
  ["Oak bench", 210],
  ["Dining chair", 89],
  ["Desk lamp", 45.5],
  ["Bookshelf", 175],
  ["Wool rug", 320],
  ["Wall mirror", 94],
  ["Cushion", 18.5],
  ["Coat rack", 68],
  ["Delivery", 120],
] as const;
export type Product = (typeof PRICES)[number][0];

const ORDER: readonly (readonly [item: Product, quantity: number, discount: number])[] = [
  ["Oak table", 1, 0],
  ["Dining chair", 6, 0.1],
  ["Oak bench", 2, 0],
  ["Bookshelf", 2, 0],
  ["Wool rug", 1, 0.15],
  ["Desk lamp", 3, 0],
  ["Cushion", 8, 0],
  ["Delivery", 1, 0],
];

const SHEET = "invoice";
/** The rows of the sheet: the letter's head, the order, and its sums. */
const [CUSTOMER, NUMBER, DATE, HEADINGS, TOP] = [1, 2, 3, 5, 6];
const END = TOP + ORDER.length;
const [SUBTOTAL, TAX, TO_PAY] = [END + 1, END + 2, END + 3];
const [ITEM, QUANTITY, PRICE, DISCOUNT, TOTAL] = [0, 1, 2, 3, 4];

const cell = (value: CellScalar): CellValue =>
  typeof value === "string" && value.startsWith("=")
    ? { kind: "formula", src: value }
    : { kind: "literal", value };

const rows: CellScalar[][] = [
  ["Invoice"],
  ["Customer", "Miller family"],
  ["Number", 2041],
  ["Date", 46112],
  [],
  ["Item", "Quantity", "Price", "Discount", "Total"],
  ...ORDER.map(([item, quantity, discount], i) => {
    const row = TOP + i + 1;
    return [
      item,
      quantity,
      `=XLOOKUP(A${row},Prices!A:A,Prices!B:B)`,
      discount,
      `=B${row}*C${row}*(1-D${row})`,
    ];
  }),
  [],
  ["Subtotal", null, null, null, `=SUM(E${TOP + 1}:E${END})`],
  ["Tax", null, null, 0.2, `=E${SUBTOTAL + 1}*D${TAX + 1}`],
  ["To pay", null, null, null, `=E${SUBTOTAL + 1}+E${TAX + 1}`],
];
const COLUMNS = ["item", "quantity", "price", "discount", "total"];

export const data = {
  rowCount: rows.length,
  columns: Object.fromEntries(
    COLUMNS.map((key, col) => [key, rows.map((row) => cell(row[col] ?? null))]),
  ),
};

const area = (from: number, to: number, first = ITEM, last = TOTAL): Range => ({
  sheet: SHEET,
  start: { row: from, col: first },
  end: { row: to, col: last },
});

/** The widths are proportions: the columns fill the sheet. */
const WIDTHS = [210, 96, 120, 110, 140];
/** The columns that a small screen leaves out, the first one first: the letter has them, too. */
export const leaving = [DISCOUNT, PRICE];

/** The invoice, and the price list it looks its prices up in. */
export const workbook: Workbook = {
  activeSheet: SHEET,
  sheets: [
    {
      id: SHEET,
      name: "Invoice",
      rowCount: rows.length + 1,
      columns: COLUMNS.map((key, col) => ({
        key,
        header: "",
        width: WIDTHS[col] ?? 0,
      })),
      validationRules: [
        {
          id: "item",
          range: area(TOP, END - 1, ITEM, ITEM),
          condition: { kind: "list", source: `=Prices!$A$1:$A$${PRICES.length}` },
          policy: "reject",
        },
        {
          id: "quantity",
          range: area(TOP, END - 1, QUANTITY, QUANTITY),
          condition: { kind: "number", comparison: { operator: "greaterThanOrEqual", value: 0 } },
          policy: "reject",
          helpText: "How many? Write a number.",
        },
        {
          id: "discount",
          range: area(TOP, END - 1, DISCOUNT, DISCOUNT),
          condition: { kind: "number", comparison: { operator: "between", min: 0, max: 1 } },
          policy: "reject",
          helpText: "Write a discount between 0% and 100%, such as 7%.",
        },
      ],
      activeCell: { row: TOP + 1, col: QUANTITY },
    },
    {
      id: "prices",
      name: "Prices",
      rowCount: 30,
      columns: [
        { key: "item", header: "", width: 160 },
        { key: "price", header: "", width: 110, numberFormat: "$#,##0.00" },
      ],
    },
  ],
};

/** Beside the letter, empty rows fill the sheet to its lower edge; over the letter, it ends with the invoice. */
export function fillRows(grid: Grid, is_beside: boolean): void {
  const count = grid.store.getWorkbook().sheets[0]?.rowCount ?? 0;
  const wanted = is_beside ? 42 : rows.length + 1;
  const [at, more] = [Math.min(count, wanted), wanted - count];
  if (more === 0) return;
  const change = { sheet: SHEET, at, count: Math.abs(more), atEnd: true };
  grid.store.applyTransaction({
    patches: [{ op: more > 0 ? "addRows" : "removeRows", ...change }],
  });
}

/** Fills the price list. */
export const prices: DocumentOp = {
  op: "setBlock",
  range: { sheet: "prices", start: { row: 0, col: 0 }, end: { row: PRICES.length - 1, col: 1 } },
  block: { rowCount: PRICES.length, colCount: 2, values: PRICES.flat() },
};

const DISCOUNT_FORMAT = "0%;;";

export function styles(is_dark: boolean): DocumentOp[] {
  const style = (range: Range, look: Style): DocumentOp => ({
    op: "setRangeStyle",
    range,
    style: look,
  });
  const blue = is_dark ? "#8ab6ff" : "#1d5fd6";
  const money = { numberFormat: { code: "$#,##0.00" } };
  const [first, last] = [TOP, END - 1];
  return [
    style(area(0, 0), { font: { bold: true, size: 20 } }),
    style(area(CUSTOMER, DATE, ITEM, ITEM), { font: { bold: true } }),
    style(area(CUSTOMER, DATE, QUANTITY, QUANTITY), { alignment: { horizontal: "left" } }),
    style(area(DATE, DATE, QUANTITY, QUANTITY), { numberFormat: { code: "mmm d, yyyy" } }),
    style(area(HEADINGS, HEADINGS), {
      font: { bold: true, color: "#ffffff" },
      fill: { solid: "#1f6f54" },
    }),
    style(area(HEADINGS, HEADINGS, QUANTITY), { alignment: { horizontal: "right" } }),
    ...ORDER.flatMap((_, i) =>
      i % 2
        ? [style(area(TOP + i, TOP + i), { fill: { solid: is_dark ? "#16211c" : "#f3f8f5" } })]
        : [],
    ),
    style(area(first, TO_PAY, PRICE, PRICE), money),
    style(area(first, TO_PAY, TOTAL, TOTAL), money),
    style(area(first, TO_PAY, DISCOUNT, DISCOUNT), { numberFormat: { code: DISCOUNT_FORMAT } }),
    // Blue is what one types.
    style(area(first, last, QUANTITY, QUANTITY), { font: { color: blue, bold: true } }),
    style(area(first, last, DISCOUNT, DISCOUNT), { font: { color: blue } }),
    style(area(TO_PAY, TO_PAY), {
      font: { bold: true, size: 13 },
      fill: { solid: is_dark ? "#173a2c" : "#dff3e8" },
    }),
    {
      op: "setSheetMeta",
      sheet: SHEET,
      patch: {
        conditionalFormats: [
          {
            range: area(first, last, TOTAL, TOTAL),
            when: {
              kind: "dataBar",
              min: { type: "number", value: 0 },
              max: { type: "autoMax" },
              color: is_dark ? "#245642" : "#cfe9dc",
              gradient: false,
            },
            style: {},
          },
        ],
      },
    },
  ];
}

/** The text in the open cell editor, before Enter. */
export interface Typed {
  readonly row: number;
  readonly col: number;
  readonly text: string;
}

export interface Line {
  readonly item: string;
  readonly quantity: number;
  readonly price: number;
  readonly discount: number;
  readonly total: number;
}

export interface Invoice {
  readonly customer: string;
  readonly number: string;
  /** Days since 1900, as Excel counts them. */
  readonly date: number;
  readonly lines: readonly Line[];
  readonly subtotal: number;
  readonly rate: number;
  readonly tax: number;
  readonly toPay: number;
}

/** The invoice as the sheet has it. While somebody types a number, it is what Enter would give. */
export function readInvoice(grid: Grid, typed?: Typed): Invoice {
  const read = (row: number, col: number): CellScalar => {
    const { resolved } = grid.store.getCell({ sheet: SHEET, row, col });
    if (typed?.row !== row || typed.col !== col) return resolved;
    const { value } = parseCellEntry(typed.text, col === DISCOUNT ? DISCOUNT_FORMAT : undefined);
    const number = value.kind === "literal" && typeof value.value === "number" ? value.value : -1;
    const is_accepted = number >= 0 && (col !== DISCOUNT || number <= 1);
    return is_accepted ? number : resolved;
  };
  const number = (row: number, col: number) => Number(read(row, col)) || 0;
  const text = (row: number) => String(read(row, QUANTITY) ?? "");
  const lines = ORDER.map((_, i) => {
    const row = TOP + i;
    const [quantity, price, discount] = [
      number(row, QUANTITY),
      number(row, PRICE),
      number(row, DISCOUNT),
    ];
    const total = typed ? quantity * price * (1 - discount) : number(row, TOTAL);
    return { item: String(read(row, ITEM) ?? ""), quantity, price, discount, total };
  });
  const rate = number(TAX, DISCOUNT);
  const subtotal = typed
    ? lines.reduce((sum, { total }) => sum + total, 0)
    : number(SUBTOTAL, TOTAL);
  const tax = typed ? subtotal * rate : number(TAX, TOTAL);
  return {
    customer: text(CUSTOMER),
    number: text(NUMBER),
    date: number(DATE, QUANTITY),
    lines,
    subtotal,
    rate,
    tax,
    toPay: typed ? subtotal + tax : number(TO_PAY, TOTAL),
  };
}

/** The quantity of a line of the letter. */
export const quantityOf = (line: number) => ({ sheet: SHEET, row: TOP + line, col: QUANTITY });

/** The line of the letter that a row of the invoice is on. */
export const lineAt = (addr: { sheet: string; row: number }) =>
  addr.sheet === SHEET ? addr.row - TOP : -1;
