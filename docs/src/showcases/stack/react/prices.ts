import type { CellValue, ColumnarData, Workbook } from "@sheetwrite/core";

export const sizes = [
  ["Low", 160, 90],
  ["Tall", 80, 200],
  ["Wide", 200, 160],
] as const;

/** More than two boards get 20 % off. */
export const SALE = "=IF(B3>2,20,0)";

const rows: readonly [label: string, value: number | string][] = [
  ["Width, cm", 120],
  ["Height, cm", 160],
  ["Boards", "=ROUND(B2/35,0)+1"],
  ["Wood, m²", "=ROUND((B1*B3+2*B2)*0.003,2)"],
  ["Price of 1 m²", 38],
  ["Work", "=20+4*B3"],
  ["Discount, %", "=IF(B3>6,10,0)"],
  ["Price, $", "=ROUND((B4*B5+B6)*(100-B7)/100,0)"],
];

const cell = (value: number | string): CellValue =>
  typeof value === "string" ? { kind: "formula", src: value } : { kind: "literal", value };

export const data: ColumnarData = {
  rowCount: rows.length,
  columns: {
    label: rows.map(([label]) => label),
    value: rows.map(([, value]) => cell(value)),
    // Shows what stands behind each result, as you change it.
    formula: rows.map((_, row) => cell(`=IFERROR(FORMULATEXT(B${row + 1}),"")`)),
  },
};

export const workbook: Workbook = {
  activeSheet: "shelf",
  sheets: [
    {
      id: "shelf",
      name: "Price",
      rowCount: rows.length,
      columns: [
        { key: "label", header: "Label", width: 130 },
        { key: "value", header: "Value", width: 90 },
        {
          key: "formula",
          header: "Formula",
          width: 300,
          cellStyle: { font: { color: "#7a8a83" } },
        },
      ],
    },
  ],
};
