import type { CellScalar, Column, DataValidationRule, Range, Workbook } from "@sheetwrite/core";

/** A place in the town, in its own units. */
export interface Place {
  readonly x: number;
  readonly y: number;
}

export interface District extends Place {
  readonly name: string;
  readonly radius: number;
  /** A square metre's rent. */
  readonly price: number;
  readonly streets: readonly [string, string, string, string];
}

export const TOWN = { width: 900, height: 660 };

const district = (
  name: string,
  x: number,
  y: number,
  radius: number,
  price: number,
  ...streets: District["streets"]
): District => ({ name, x, y, radius, price, streets });

export const districts: readonly District[] = [
  district("Old Town", 455, 300, 92, 29, "Mill Lane", "Bell Street", "Castle Row", "Market Hill"),
  district("Harbour", 730, 452, 100, 33, "Dock Road", "Pier Street", "Sail Lane", "Quay Side"),
  district("Station", 235, 390, 98, 21, "Track Street", "Platform Road", "Clock Lane", "Depot Way"),
  district("University", 300, 150, 104, 24, "Library Road", "College Lane", "Oak Walk", "Ink Row"),
  district("Gardens", 680, 150, 112, 26, "Rose Street", "Fern Lane", "Orchard Road", "Willow Way"),
  district("Hillside", 470, 545, 98, 18, "High Road", "Stone Steps", "View Street", "Ridge Lane"),
];

/** The middle of the river, from the left edge of the town to the right one. */
export const riverAt = (x: number) =>
  395 - x * 0.12 + Math.sin(x / 130) * 34 + Math.max(0, x - 560) * 0.28;

/** Numbers between 0 and 1, the same ones on every visit. */
function dice(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let bits = Math.imul(state ^ (state >>> 15), 1 | state);
    bits = (bits + Math.imul(bits ^ (bits >>> 7), 61 | bits)) ^ bits;
    return ((bits ^ (bits >>> 14)) >>> 0) / 2 ** 32;
  };
}

const COUNT = 1200;
const EDGE = 18;
/** February 1, 2027, as Excel counts days. */
const FIRST_DAY = 46_419;

const roll = dice(41);
/** Between -1 and 1, mostly near 0. */
const near = () => (roll() + roll() + roll()) / 1.5 - 1;

function place({ x, y, radius }: District): Place {
  for (;;) {
    const at = { x: x + near() * radius * 1.25, y: y + near() * radius };
    const is_in_town =
      at.x > EDGE && at.x < TOWN.width - EDGE && at.y > EDGE && at.y < TOWN.height - EDGE;
    if (is_in_town && Math.abs(at.y - riverAt(at.x)) > 30) return at;
  }
}

export interface Flat extends Place {
  readonly number: number;
  readonly cells: readonly CellScalar[];
}

/** The flats to rent; a flat's number leads from its row to its place. */
export const flats: readonly Flat[] = Array.from({ length: COUNT }, (_, i) => {
  const found = districts[Math.floor(roll() * districts.length)] ?? districts[0]!;
  const at = place(found);
  const rooms = 1 + Math.floor(roll() * roll() * 5 + roll() * 0.9);
  const size = Math.round(18 + rooms * 19 + roll() * 16);
  const street = found.streets[Math.floor(roll() * 4)];
  const address = `${street} ${1 + Math.floor(roll() * 88)}`;
  const rent = Math.round((size * found.price * (0.8 + roll() * 0.45)) / 10) * 10;
  const free = FIRST_DAY + Math.floor(roll() * 90);
  return { ...at, number: i + 1, cells: [i + 1, address, found.name, rooms, size, rent, free] };
});

export const SHEET = "flats";
export const [NUMBER, ADDRESS, DISTRICT, ROOMS, SIZE, RENT, FREE] = [0, 1, 2, 3, 4, 5, 6];
const HEADINGS = ["No.", "Address", "District", "Rooms", "Size", "Rent", "Free from"];
const FORMATS: Readonly<Record<number, string>> = {
  [SIZE]: '0" m²"',
  [RENT]: "$#,##0",
  [FREE]: "mmm d",
};
/** The widths are proportions: the columns fill the sheet. */
const WIDTHS = [58, 158, 112, 82, 82, 92, 104];
const columns: Column[] = HEADINGS.map((heading, col) => ({
  key: heading,
  header: "",
  width: WIDTHS[col] ?? 0,
  ...(FORMATS[col] === undefined ? {} : { numberFormat: FORMATS[col] }),
}));
/** The columns that a small screen leaves out, the first one first. */
export const leaving = [NUMBER, FREE, SIZE, ROOMS];
/** Each column's longest text; a heading also needs room for its filter button. */
export const longest = [
  "No. ____",
  "Platform Road 88",
  "University __",
  "Rooms ___",
  "Size ____",
  "Rent ____",
  "Free from ___",
];

const area = (from: number, to: number, col: number, last = col): Range => ({
  sheet: SHEET,
  start: { row: from, col },
  end: { row: to, col: last },
});
export const headings = area(0, 0, NUMBER, FREE);

const rules: DataValidationRule[] = [
  {
    id: "rent",
    range: area(1, COUNT, RENT),
    condition: { kind: "number", comparison: { operator: "greaterThan", value: 0 } },
    policy: "reject",
    helpText: "Write the rent as a number, such as 1400.",
  },
  {
    id: "rooms",
    range: area(1, COUNT, ROOMS),
    condition: {
      kind: "number",
      integer: true,
      comparison: { operator: "between", min: 1, max: 9 },
    },
    policy: "reject",
    helpText: "Write how many rooms, from 1 to 9.",
  },
  {
    id: "district",
    range: area(1, COUNT, DISTRICT),
    condition: { kind: "list", values: districts.map(({ name }) => name) },
    policy: "reject",
    helpText: "Choose a district from the list.",
  },
];

export const workbook: Workbook = {
  activeSheet: SHEET,
  sheets: [
    {
      id: SHEET,
      name: "Flats",
      rowCount: COUNT + 1,
      columns,
      frozenRows: 1,
      autoFilter: { range: area(0, COUNT, NUMBER, FREE) },
      validationRules: rules,
      activeCell: { row: 1, col: ADDRESS },
    },
  ],
};

export const data = {
  rowCount: COUNT + 1,
  columns: Object.fromEntries(
    HEADINGS.map((heading, col) => [
      heading,
      [heading, ...flats.map(({ cells }) => cells[col] ?? null)],
    ]),
  ),
};
