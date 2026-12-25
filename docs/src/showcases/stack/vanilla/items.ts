import type { CellValue, Workbook } from "@sheetwrite/core";

const ITEMS: [item: string, quantity: number, price: number][] = [
  ["Oak table", 2, 640],
  ["Oak bench", 4, 210],
  ["Dining chair", 8, 89],
  ["Desk lamp", 6, 45.5],
  ["Bookshelf", 3, 175],
  ["Wool rug", 2, 320],
  ["Coat rack", 1, 68],
  ["Side table", 2, 130],
  ["Floor lamp", 2, 149],
  ["Linen curtain", 4, 72],
  ["Wall shelf", 3, 39],
  ["Table runner", 2, 24],
  ["Doormat", 1, 29],
  ["Plant stand", 3, 34.5],
  ["Mirror", 2, 94],
  ["Cushion", 12, 18.5],
  ["Delivery", 1, 120],
  ["Assembly, hour", 5, 48],
];
const END = ITEMS.length;
const [SUBTOTAL, TAX, TOTAL] = [END + 1, END + 2, END + 3];
export const total = { sheet: "invoice", row: TOTAL - 1, col: 3 };
export const lastRow = { sheet: "invoice", start: { ...total, col: 0 }, end: total };

const value = (value: string | number | null): CellValue => ({ kind: "literal", value });
const formula = (src: string): CellValue => ({ kind: "formula", src });

export const data = {
  rowCount: TOTAL,
  columns: {
    item: [
      ...ITEMS.map(([item]) => value(item)),
      value("Subtotal"),
      value("Tax, 20%"),
      value("Total"),
    ],
    quantity: [
      ...ITEMS.map(([, quantity]) => value(quantity)),
      value(null),
      value(null),
      value(null),
    ],
    price: [...ITEMS.map(([, , price]) => value(price)), value(null), value(null), value(null)],
    total: [
      ...ITEMS.map((_, row) => formula(`=B${row + 1}*C${row + 1}`)),
      formula(`=SUM(D1:D${END})`),
      formula(`=D${SUBTOTAL}*20%`),
      formula(`=D${SUBTOTAL}+D${TAX}`),
    ],
  },
};

const text = { headerStyle: { font: { bold: true }, alignment: { horizontal: "left" } } } as const;
const number = {
  headerStyle: { font: { bold: true }, alignment: { horizontal: "right" } },
} as const;

/** The widths are proportions: the columns fill the sheet. */
export const workbook: Workbook = {
  activeSheet: "invoice",
  sheets: [
    {
      id: "invoice",
      name: "Invoice",
      rowCount: TOTAL,
      columns: [
        { key: "item", header: "Item", width: 150, ...text },
        { key: "quantity", header: "Quantity", width: 78, numberFormat: "#,##0", ...number },
        { key: "price", header: "Price", width: 86, numberFormat: "$#,##0.00", ...number },
        { key: "total", header: "Total", width: 94, numberFormat: "$#,##0.00", ...number },
      ],
    },
  ],
};
