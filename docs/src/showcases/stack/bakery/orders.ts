import {
  type CellScalar,
  type CellValue,
  createRowBridge,
  type DataValidationCondition,
  type RowBridgeCell,
  type RowBridgeProjection,
  type Workbook,
} from "@sheetwrite/core";

export const STEPS = ["Ordered", "Baking", "Ready"] as const;
export type Step = (typeof STEPS)[number];
export const CAKES = ["Chocolate", "Strawberry", "Lemon", "Blueberry", "Vanilla", "Pistachio"];

/** What a person typed, so a field can also be empty. */
type Fields = Partial<
  Record<"customer" | "cake" | "layers" | "candles" | "time" | "step", CellScalar>
>;
export type Order = Fields & { readonly id: string };

const order = (
  customer: string,
  cake: string,
  layers: number,
  candles: number,
  hour: number,
  step: Step,
) => ({ customer, cake, layers, candles, time: hour / 24, step });

export const today: readonly Order[] = [
  order("Mia Olsen", "Strawberry", 2, 6, 10, "Ready"),
  order("Café Lund", "Chocolate", 1, 0, 10.5, "Ready"),
  order("Ben Carter", "Lemon", 2, 0, 11, "Ready"),
  order("Aisha Khan", "Blueberry", 3, 9, 11.5, "Baking"),
  order("Tom Reed", "Chocolate", 2, 4, 12, "Baking"),
  order("Library", "Vanilla", 1, 0, 12.5, "Baking"),
  order("Sofia Rossi", "Pistachio", 3, 0, 13, "Baking"),
  order("Emma Wolf", "Strawberry", 1, 3, 13.5, "Ordered"),
  order("Noah Berg", "Chocolate", 3, 8, 14, "Ordered"),
  order("School 12", "Lemon", 2, 0, 14.5, "Ordered"),
  order("Lena Fox", "Blueberry", 1, 5, 15, "Ordered"),
  order("Hugo Marin", "Vanilla", 3, 7, 16, "Ordered"),
].map((fields, i) => ({ id: `order-${i + 1}`, ...fields }));

export const SHEET = "orders";
/** The widths are proportions: the columns fill the sheet. */
const columns = [
  { key: "customer", header: "Customer", width: 165 },
  { key: "cake", header: "Cake", width: 125 },
  { key: "layers", header: "Layers", width: 90 },
  { key: "candles", header: "Candles", width: 90 },
  { key: "time", header: "Collected at", width: 110, numberFormat: "h:mm" },
  { key: "step", header: "Status", width: 125 },
  { key: "price", header: "Price", width: 113, numberFormat: "$0.00" },
];
const columnOf = (name: string) => columns.findIndex(({ key }) => key === name);
export const STEP = columnOf("step");
/** The columns that a small screen leaves out, the first one first. */
export const leaving = ["price", "candles", "time"].map(columnOf);

const rule = (key: string, condition: DataValidationCondition, helpText: string) => {
  const col = columnOf(key);
  const range = { sheet: SHEET, start: { row: 0, col }, end: { row: today.length - 1, col } };
  return { id: key, range, condition, policy: "reject" as const, helpText };
};
const whole = (min: number, max: number): DataValidationCondition => ({
  kind: "number",
  integer: true,
  comparison: { operator: "between", min, max },
});

export const workbook: Workbook = {
  activeSheet: SHEET,
  sheets: [
    {
      id: SHEET,
      name: "Orders",
      rowCount: today.length,
      columns,
      validationRules: [
        rule("cake", { kind: "list", values: CAKES }, "Choose a cake from the list."),
        rule("layers", whole(1, 4), "A cake has 1 to 4 layers."),
        rule("candles", whole(0, 12), "A cake has room for 12 candles."),
        rule("step", { kind: "list", values: STEPS }, "Choose Ordered, Baking or Ready."),
      ],
    },
  ],
};

/** The sheet's rows: the orders, and a price that the sheet calculates. */
export const data = {
  rowCount: today.length,
  columns: {
    ...Object.fromEntries(
      columns.map(({ key }) => [key, today.map((row) => row[key as keyof Order] ?? null)]),
    ),
    price: today.map((_, i): CellValue => ({
      kind: "formula",
      src: `=14+12*C${i + 1}+0.5*D${i + 1}`,
    })),
  },
};

let next_id = today.length + 1;
/** Tells the app which order a change in the sheet belongs to. */
export const bridge = createRowBridge({
  columns,
  defaultRows: today as readonly Record<string, CellScalar>[],
  getRowId: ({ id }) => String(id),
  sheet: SHEET,
  createRowId: () => `order-${next_id++}`,
});
/** Rows can be added and removed, so an order's row is where the bridge has its ID. */
export const idAt = (row: number) => bridge.rowIds(SHEET)[row] ?? undefined;
export const rowOf = (id: string) => bridge.rowIds(SHEET).indexOf(id);

/** The orders after a change in the sheet. */
export function changed(
  orders: readonly Order[],
  { deltas }: RowBridgeProjection<string>,
): readonly Order[] {
  let result = orders;
  for (const delta of deltas) {
    if (delta.kind === "row-structure" && delta.action === "delete") {
      result = result.filter(({ id }) => !delta.removed.includes(id));
    } else if (delta.kind === "row-structure" && delta.action === "insert") {
      result = [...result, ...delta.inserted.flatMap((id) => (id === null ? [] : [{ id }]))];
    }
    const cells: readonly RowBridgeCell<string>[] =
      delta.kind === "cell" ? [delta.cell] : "cells" in delta ? delta.cells : [];
    for (const { rowId, columnKey, next } of cells) {
      if (columnKey === null) continue;
      const value = next?.kind === "literal" ? next.value : null;
      result = result.map((row) => (row.id === rowId ? { ...row, [columnKey]: value } : row));
    }
  }
  return result;
}
