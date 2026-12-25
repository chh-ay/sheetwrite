import {
  type CellScalar,
  type Column,
  type ConditionalFormatRule,
  colToA1,
  type DocumentOp,
  type Range,
  type Workbook,
} from "@sheetwrite/core";

import { seededRandom } from "../../../lib/random.js";

/** Half hours, from 7:00 to 21:00. */
export const SLOTS = 28;
/** The column of the first half hour. */
export const FIRST = 4;
/** The row of the first person: the guests and each role's need stand above. */
export const TOP = 4;

/** A role's colour, its colour as text on white, its pay for an hour, and how many guests one person serves. */
export const ROLES = {
  Barista: { color: "#8b7bff", text: "#5a48d6", pay: 18, guests: 32 },
  Kitchen: { color: "#ff6b4a", text: "#c93d1e", pay: 19, guests: 30 },
  Service: { color: "#2fcf8e", text: "#0c7d51", pay: 16, guests: 20 },
} as const;
export type Role = keyof typeof ROLES;
export const ROLE_NAMES = Object.keys(ROLES) as Role[];

/** Everybody's usual shift, in half hours after 7:00. */
const SHIFTS: readonly (readonly [name: string, role: Role, from: number, to: number])[] = [
  ["Ana", "Barista", 0, 14],
  ["Ben", "Barista", 0, 15],
  ["Carla", "Barista", 13, 28],
  ["David", "Barista", 0, 0],
  ["Emma", "Kitchen", 0, 14],
  ["Farid", "Kitchen", 6, 19],
  ["Grace", "Kitchen", 14, 28],
  ["Hugo", "Kitchen", 16, 28],
  ["Ines", "Service", 0, 14],
  ["Jonas", "Service", 1, 12],
  ["Kim", "Service", 9, 19],
  ["Leo", "Service", 15, 28],
  ["Maya", "Service", 21, 28],
  ["Noah", "Service", 0, 0],
];
export const PEOPLE = SHIFTS.map(([name, role]) => ({ name, role }));
const ROWS = TOP + PEOPLE.length;

const DAYS = [
  { name: "Monday", busy: 1 },
  { name: "Tuesday", busy: 0.85 },
  { name: "Wednesday", busy: 0.95 },
  { name: "Thursday", busy: 1 },
  { name: "Friday", busy: 1.2, extra: { Noah: [8, 25] } },
  { name: "Saturday", busy: 1.3, extra: { Noah: [8, 25], David: [4, 18] } },
  { name: "Sunday", busy: 1.1, extra: { Noah: [8, 25] } },
] as const;

export const time = (slot: number) => `${7 + Math.floor(slot / 2)}:${slot % 2 ? "30" : "00"}`;

/** Breakfast, lunch and dinner. */
function guests_at(slot: number): number {
  const meal = (guests: number, at: number, length: number) =>
    guests * Math.exp(-((slot - at) ** 2) / length);
  return 6 + meal(26, 3, 8) + meal(52, 12, 9) + meal(34, 23, 12);
}

/** A day's rows: the guests, the people that each role needs, and the shifts, 1 for each half hour. */
function day_rows(day: (typeof DAYS)[number], index: number): CellScalar[][] {
  const random = seededRandom(index + 3);
  const slots = Array.from({ length: SLOTS }, (_, slot) => slot);
  const column = (slot: number) => colToA1(FIRST + slot);
  const of_role = (col: string, row: number) =>
    `=SUMIFS(${col}$${TOP + 1}:${col}$${ROWS},$B$${TOP + 1}:$B$${ROWS},B${row})`;
  const extra: Partial<Record<string, readonly [number, number]>> = "extra" in day ? day.extra : {};
  return [
    ["Guests", null, null, null, ...slots.map((slot) => Math.round(day.busy * guests_at(slot)))],
    ...ROLE_NAMES.map((role, r) => [
      "Needed",
      role,
      of_role("C", r + 2),
      of_role("D", r + 2),
      ...slots.map((slot) => `=ROUNDUP(${column(slot)}1/${ROLES[role].guests},0)`),
    ]),
    ...SHIFTS.map(([name, role, ...usual], p) => {
      const [from, to] = extra[name] ?? usual;
      // After Monday, a shift starts and ends a little earlier or later.
      const move = index === 0 || from === to ? 0 : Math.round(random() * 3) - 1;
      const start = from === 0 ? 0 : from + move;
      const end = to === SLOTS ? SLOTS : to + move;
      const row = TOP + p + 1;
      return [
        name,
        role,
        `=COUNT(${column(0)}${row}:${column(SLOTS - 1)}${row})/2`,
        `=C${row}*${ROLES[role].pay}`,
        ...slots.map((slot) => (slot >= start && slot < end ? 1 : null)),
      ];
    }),
  ];
}

const area = (sheet: string, rows: [number, number], cols: [number, number]): Range => ({
  sheet,
  start: { row: rows[0], col: cols[0] },
  end: { row: rows[1], col: cols[1] },
});
const TIMES: [number, number] = [FIRST, FIRST + SLOTS - 1];

/** What stands in the seven sheets. */
export function week(): DocumentOp[] {
  return DAYS.flatMap((day, index): DocumentOp[] => {
    const cells = day_rows(day, index).flat();
    const is_formula = (cell: CellScalar) => typeof cell === "string" && cell.startsWith("=");
    return [
      {
        op: "setBlock",
        range: area(day.name, [0, ROWS - 1], [0, FIRST + SLOTS - 1]),
        block: {
          rowCount: ROWS,
          colCount: FIRST + SLOTS,
          values: cells.map((cell) => (is_formula(cell) ? null : cell)),
          formulas: cells.flatMap((cell, at): [number, string][] =>
            is_formula(cell) ? [[at, String(cell)]] : [],
          ),
        },
      },
      {
        op: "setRangeStyle",
        range: area(day.name, [0, TOP - 1], [0, FIRST - 1]),
        style: { font: { bold: true } },
      },
      {
        // A shift is its colour, without its number.
        op: "setRangeStyle",
        range: area(day.name, [TOP, ROWS - 1], TIMES),
        style: { numberFormat: { code: ";;;" } },
      },
    ];
  });
}

/** The sheets' colours: rules that read the cells. */
export function colors(is_dark: boolean): DocumentOp[] {
  return DAYS.map(({ name: sheet }) => {
    const shifts: [number, number] = [TOP, ROWS - 1];
    const by_role = ROLE_NAMES.flatMap((role): ConditionalFormatRule[] => {
      const { color, text } = ROLES[role];
      return [
        {
          range: area(sheet, shifts, TIMES),
          when: { kind: "formula", source: `=AND(E${TOP + 1}=1,$B${TOP + 1}="${role}")` },
          style: { fill: { solid: color } },
        },
        {
          range: area(sheet, [1, ROWS - 1], [1, 1]),
          when: { kind: "formula", source: `=B2="${role}"` },
          style: { font: { color: is_dark ? color : text, bold: true } },
        },
      ];
    });
    const too_few = `=E2>COUNTIFS($B$${TOP + 1}:$B$${ROWS},$B2,E$${TOP + 1}:E$${ROWS},1)`;
    const conditionalFormats: ConditionalFormatRule[] = [
      ...by_role,
      {
        range: area(sheet, [1, TOP - 1], TIMES),
        when: { kind: "formula", source: too_few },
        style: { fill: { solid: "#ffd0c7" }, font: { color: "#b3200c", bold: true } },
      },
      {
        range: area(sheet, [0, 0], TIMES),
        when: {
          kind: "colorScale",
          points: [
            { type: "min", color: "#fff6dc" },
            { type: "max", color: "#ffc93c" },
          ],
        },
        style: { font: { color: "#3b2c00" } },
      },
      {
        range: area(sheet, shifts, [2, 2]),
        when: {
          kind: "dataBar",
          min: { type: "number", value: 0 },
          max: { type: "number", value: 10 },
          color: is_dark ? "#3a5b4c" : "#bfe6d4",
          gradient: false,
          maxLength: 45, // The bar ends before the number.
        },
        style: {},
      },
    ];
    return { op: "setSheetMeta", sheet, patch: { conditionalFormats } };
  });
}

/** A sheet for each day. A small screen has room for the names and the shifts alone. */
export function cafe(is_small: boolean): Workbook {
  const hour = (slot: number) => (innerWidth < 1700 ? time(slot).replace(":00", "") : time(slot));
  const columns: Column[] = [
    { key: "name", header: "Name", width: is_small ? 60 : 92 },
    { key: "role", header: "Role", width: 84, visible: !is_small },
    { key: "hours", header: "Hours", width: 62, numberFormat: "0.0", visible: !is_small },
    { key: "pay", header: "Pay", width: 72, numberFormat: "$#,##0", visible: !is_small },
    ...Array.from({ length: SLOTS }, (_, slot) => ({
      key: `slot${slot}`,
      header: slot % 2 ? " " : hour(slot),
      width: is_small ? 10 : 36,
    })),
  ];
  const above = Array.from({ length: TOP }, (_, row) => row);
  return {
    activeSheet: DAYS[0].name,
    sheets: DAYS.map(({ name }) => ({
      id: name,
      name,
      rowCount: ROWS,
      columns,
      ...(is_small ? { hiddenRows: new Set(above) } : { frozenRows: TOP }),
    })),
  };
}
