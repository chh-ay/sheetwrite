import type { Grid } from "@sheetwrite/core";

import { FIRST, PEOPLE, ROLE_NAMES, type Role, SLOTS, TOP } from "./cafe.js";

/** Nobody works more than nine hours. */
const LONGEST = 18;

/** The day that the sheet shows. */
export interface Day {
  readonly name: string;
  /** How wide the sheet shows a half hour. */
  readonly slotWidth: number;
  readonly hours: number;
  readonly pay: number;
  /** For each half hour, who works, as places in `PEOPLE`. */
  readonly working: readonly (readonly number[])[];
  /** For each half hour, how many people of a role are missing. */
  readonly missing: Readonly<Record<Role, readonly number[]>>;
}

/** Reads the day from the sheet's cells. */
export function readDay(grid: Grid): Day {
  const sheet = grid.getActiveSheet();
  const cell = (row: number, col: number) =>
    Number(grid.store.getCell({ sheet, row, col }).resolved);
  const slots = Array.from({ length: SLOTS }, (_, slot) => FIRST + slot);
  const total = (col: number) => ROLE_NAMES.reduce((sum, _, r) => sum + cell(1 + r, col), 0);
  const working = slots.map((col) =>
    PEOPLE.flatMap((_, person) => (cell(TOP + person, col) === 1 ? [person] : [])),
  );
  const missing = ROLE_NAMES.map((role, r) => [
    role,
    slots.map((col, slot) => {
      const here = working[slot]?.filter((person) => PEOPLE[person]?.role === role) ?? [];
      return Math.max(0, cell(1 + r, col) - here.length);
    }),
  ]);
  return {
    name: sheet,
    slotWidth: grid.store.getWorkbook().sheets[0]?.columns[FIRST]?.width ?? 0,
    hours: total(2),
    pay: total(3),
    working,
    missing: Object.fromEntries(missing),
  };
}

/** The whole gap around a half hour: its first and its last one. */
export function gapAt(day: Day, role: Role, slot: number): { from: number; to: number } {
  const missing = day.missing[role];
  let [from, to] = [slot, slot];
  while (missing[from - 1]) from -= 1;
  while (missing[to + 1]) to += 1;
  return { from, to };
}

/**
 * Who can fill the gap around `slot`, and with which half hours: a shift beside
 * the gap gets longer; else somebody with a day off comes; else the nearest
 * shift starts earlier or ends later. A shift never has a hole.
 */
export function whoFills(day: Day, role: Role, slot: number) {
  const { from, to } = gapAt(day, role, slot);
  const ways = PEOPLE.flatMap((somebody, person) => {
    if (somebody.role !== role || day.working[slot]?.includes(person)) return [];
    const shift = day.working.flatMap((here, at) => (here.includes(person) ? [at] : []));
    const [first, last] = [shift[0], shift.at(-1)];
    if (first === undefined || last === undefined) return [{ person, from, to, far: 0.5 }];
    const way =
      slot < first
        ? { from, to: first - 1, far: Math.max(0, first - 1 - to) }
        : { from: last + 1, to, far: Math.max(0, from - last - 1) };
    return shift.length + way.to - way.from + 1 <= LONGEST ? [{ person, ...way }] : [];
  });
  return ways.sort((a, b) => a.far - b.far)[0];
}
