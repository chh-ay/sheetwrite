import type { Column, ConditionalFormatRule, Store, Workbook } from "@sheetwrite/core";

/* A small restaurant's Friday: a row for each person, a column for each half hour. */

export type Role = "Kitchen" | "Floor" | "Bar";

export interface Person {
  readonly name: string;
  readonly role: Role;
  /** Dollars an hour. */
  readonly wage: number;
  /** The first half hour of the shift, and the one after its last. */
  readonly from: number;
  readonly to: number;
}

/** The shift that Marta can't take. */
export const OPEN = { name: "Marta", from: 3, to: 12 };

export const people: readonly Person[] = [
  { name: "Clara", role: "Floor", wage: 15, from: 0, to: 0 },
  { name: "Ben", role: "Floor", wage: 16, from: 0, to: 0 },
  { name: "Nora", role: "Floor", wage: 17, from: 0, to: 0 },
  { name: "Zara", role: "Floor", wage: 15, from: 0, to: 12 },
  { name: "Emil", role: "Floor", wage: 15, from: 1, to: 13 },
  { name: "Theo", role: "Floor", wage: 16, from: 4, to: 16 },
  { name: "Mia", role: "Kitchen", wage: 21, from: 0, to: 14 },
  { name: "Omar", role: "Kitchen", wage: 19, from: 2, to: 12 },
  { name: "Ines", role: "Kitchen", wage: 19, from: 3, to: 13 },
  { name: "Vera", role: "Bar", wage: 17, from: 1, to: 15 },
];

const guests = [14, 24, 40, 56, 64, 64, 64, 64, 64, 64, 64, 56, 40, 22, 12, 8];
const slots = guests.map((_, slot) => slot);

/** `17:00`, `17:30` … */
export const time = (slot: number): string =>
  `${(17 + Math.floor(slot / 2)) % 24}:${slot % 2 === 0 ? "00" : "30"}`;

const narrow = matchMedia("(max-width: 44rem)").matches;
const NAME = narrow ? 92 : 122;
const HOURS = narrow ? 44 : 64;
const PAY = 72;
/** Where the half hours start in the grid, and how wide each is. */
export const EVENING = { left: 48 + NAME + HOURS + (narrow ? 0 : PAY), slot: narrow ? 28 : 61 };
/** Rows above the people, and columns before the half hours. */
const TOP = 4;
const LEFT = 3;
const LAST = TOP + people.length;

export const COLORS: Readonly<Record<Role, string>> = {
  Kitchen: "#ff6b4a",
  Floor: "#3fdd9b",
  Bar: "#9d8fff",
};

const columns: Column[] = [
  { key: "name", header: "Friday", width: NAME },
  { key: "hours", header: "Hours", width: HOURS, numberFormat: "0.0;;" },
  { key: "pay", header: "Pay", width: PAY, numberFormat: "$#,##0;;", visible: !narrow },
  ...slots.map((slot) => ({
    key: `slot${slot}`,
    header: narrow && slot % 2 === 1 ? " " : narrow ? String((17 + slot / 2) % 24) : time(slot),
    width: EVENING.slot,
  })),
];

const at = (slot: number): string => String.fromCharCode(65 + LEFT + slot);
const total = (column: string): string => `=SUM(${column}${TOP + 1}:${column}${LAST})`;

/** The rows as people read them. Text that starts with "=" is a formula. */
const rows: (string | number | null)[][] = [
  ["Guests", null, null, ...guests],
  ["Needed: 1 for", 8, null, ...slots.map((slot) => `=ROUNDUP(${at(slot)}1/$B$2,0)`)],
  ["People here", total("B"), total("C"), ...slots.map((slot) => total(at(slot)))],
  ["Missing", `=MAX(D4:${at(15)}4)`, null, ...slots.map((s) => `=MAX(0,${at(s)}2-${at(s)}3)`)],
  ...people.map(({ name, wage, from, to }, index) => {
    const row = TOP + index + 1;
    return [
      name,
      `=SUM(D${row}:${at(15)}${row})/2`,
      `=B${row}*${wage}`,
      ...slots.map((slot) => (slot >= from && slot < to ? 1 : null)),
    ];
  }),
];

export const data = {
  rowCount: rows.length,
  columns: Object.fromEntries(
    columns.map(({ key }, column) => [
      key,
      rows.map((row) => {
        const content = row[column] ?? null;
        return typeof content === "string" && content.startsWith("=")
          ? ({ kind: "formula", src: content } as const)
          : content;
      }),
    ]),
  ),
};

const range = (top: number, left: number, bottom: number, right: number) => ({
  sheet: "friday",
  start: { row: top, col: left },
  end: { row: bottom, col: right },
});
const right = LEFT + slots.length - 1;

/** A person's half hours as cells of the sheet. */
export const cellsOf = (person: number, from: number, to: number) =>
  range(TOP + person, LEFT + from, TOP + person, LEFT + to - 1);

const INK = "#0d1f17";
const conditionalFormats: ConditionalFormatRule[] = [
  ...people.map(({ role }, index): ConditionalFormatRule => ({
    range: range(TOP + index, 0, TOP + index, 0),
    when: { kind: "noBlanks" },
    style: { fill: { solid: COLORS[role] }, font: { color: INK, bold: true } },
  })),
  ...(Object.entries(COLORS) as [Role, string][]).map(([role, color]): ConditionalFormatRule => ({
    range: range(TOP, LEFT, LAST - 1, right),
    when: {
      kind: "formula",
      source: `=AND(D${TOP + 1}=1,OR(${people.flatMap((person, index) => (person.role === role ? [`ROW()=${TOP + index + 1}`] : [])).join(",")}))`,
    },
    // The 1 has the color of its cell.
    style: { fill: { solid: color }, font: { color } },
  })),
  {
    range: range(1, 1, 1, 1),
    when: { kind: "noBlanks" },
    style: { numberFormat: { code: "0" } },
  },
  {
    range: range(3, 1, 3, right),
    when: { kind: "greaterThan", value: 0 },
    style: {
      numberFormat: { code: "0" },
      fill: { solid: "#e5322d" },
      font: { color: "#ffffff", bold: true },
    },
  },
  {
    range: range(3, 1, 3, right),
    when: { kind: "equal", value: 0 },
    style: { numberFormat: { code: ";;" } },
  },
];

export const workbook: Workbook = {
  activeSheet: "friday",
  sheets: [
    {
      id: "friday",
      name: "Friday",
      rowCount: rows.length,
      columns,
      frozenRows: TOP,
      frozenCols: 2,
      conditionalFormats,
    },
  ],
};

/** What the planner draws, all of it read from the sheet. */
export interface Evening {
  readonly needed: readonly number[];
  /** For each person, whether they are there in each half hour. */
  readonly shifts: readonly (readonly boolean[])[];
  /** People missing at the worst moment. */
  readonly missing: number;
  readonly pay: number;
}

export const NOTHING: Evening = {
  needed: slots.map(() => 0),
  shifts: people.map(() => slots.map(() => false)),
  missing: 0,
  pay: 0,
};

export function readEvening(store: Store): Evening {
  const read = (row: number, col: number) => store.getCell({ sheet: "friday", row, col }).resolved;
  return {
    needed: slots.map((slot) => Number(read(1, LEFT + slot))),
    shifts: people.map((_, person) => slots.map((slot) => read(TOP + person, LEFT + slot) === 1)),
    missing: Number(read(3, 1)),
    pay: Number(read(2, 2)),
  };
}
