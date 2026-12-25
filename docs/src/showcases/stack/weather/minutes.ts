import type { Column, DataSource, RowData, Workbook } from "@sheetwrite/core";

export const SHEET = "weather";
export const MINUTES = 1_000_000;
export const DAY = 1440;
export const DAYS = Math.ceil(MINUTES / DAY);
/** January 1, 2025, as Excel counts days. */
const FIRST_DAY = 45_658;

export interface Weather {
  readonly temperature: number;
  readonly rain: number;
  readonly wind: number;
  readonly sun: number;
}

/** The same number between 0 and 1 for the same `n`. */
function chance(n: number): number {
  let bits = Math.imul(n ^ (n >>> 15), 0x2c1b3c6d);
  bits = Math.imul(bits ^ (bits >>> 12), 0x297a2d39);
  return ((bits ^ (bits >>> 15)) >>> 0) / 2 ** 32;
}

/** Moves softly from one chance to the next. */
function drift(at: number, series: number): number {
  const step = Math.floor(at);
  const part = at - step;
  const soft = part * part * (3 - 2 * part);
  return chance(step * 7919 + series) * (1 - soft) + chance((step + 1) * 7919 + series) * soft;
}

const turn = (part: number) => Math.cos(part * 2 * Math.PI);
const tenth = (value: number) => Math.round(value * 10) / 10;

/** The weather in one minute, from the season, the hour, and days that are colder or warmer. */
export function weatherAt(minute: number): Weather {
  const day = minute / DAY;
  const hour = (minute % DAY) / 60;
  const season = -turn((day - 15) / 365.25);
  const cloud = drift(day / 1.7, 3) * 0.65 + drift(day * 3, 5) * 0.35;
  const front = (drift(day / 5, 1) - 0.5) * 13 + (drift(day / 1.3, 2) - 0.5) * 5;
  const daylight = 6.2 + season * 2;
  const from_noon = Math.abs(hour - 13);
  const height = from_noon < daylight ? Math.cos((from_noon / daylight) * (Math.PI / 2)) : 0;
  const afternoon = turn((hour - 15) / 24) * (3 + season * 1.8) * (1.25 - cloud);
  return {
    temperature: tenth(9.5 + season * 9.5 + front + afternoon + (chance(minute) - 0.5) * 0.3),
    rain: cloud > 0.62 ? tenth((cloud - 0.62) * drift(minute / 25, 9) * 12) : 0,
    wind: Math.round(4 + drift(day * 2.2, 11) * 26 + chance(minute + 5) * 3),
    sun: Math.round(height * (1 - cloud * 0.8) * 100) / 100,
  };
}

/** The rows and columns that the sheet asks for; the others are never made. */
export const source: DataSource = {
  capabilities: { columns: "windowed" },
  async getRows({ start, end, columns }) {
    const keys = columns.flatMap((band) => band.keys);
    const rows = Array.from({ length: Math.min(end, MINUTES) - start }, (_, i): RowData => {
      const minute = start + i;
      const day = FIRST_DAY + Math.floor(minute / DAY);
      const row: RowData = { day, time: (minute % DAY) / DAY, ...weatherAt(minute) };
      return Object.fromEntries(keys.map((key) => [key, row[key] ?? null]));
    });
    return { start, columns, rows };
  },
};

/** The widths are proportions: the columns fill the sheet. */
const columns: Column[] = [
  { key: "day", header: "Day", width: 130, numberFormat: "mmm d, yyyy" },
  { key: "time", header: "Time", width: 80, numberFormat: "h:mm" },
  { key: "temperature", header: "Temperature", width: 110, numberFormat: '0.0"°"' },
  { key: "rain", header: "Rain", width: 100, numberFormat: '0.0" mm";;"–"' },
  { key: "wind", header: "Wind", width: 100, numberFormat: '0" km/h"' },
  { key: "sun", header: "Sun", width: 90, numberFormat: "0%;;" },
];
export const TEMPERATURE = 2;
/** The columns that a small screen leaves out, the first one first. */
export const leaving = [5, 4, 3];
/** The longest text of each column: the sheet's rows come later. */
export const longest = ["Nov 26, 2026", "23:59", "-20.0°", "10.0 mm", "33 km/h", "100%"];

export const workbook: Workbook = {
  activeSheet: SHEET,
  sheets: [{ id: SHEET, name: "Weather", rowCount: MINUTES, columns }],
};

const day_format = new Intl.DateTimeFormat("en-US", { dateStyle: "full", timeZone: "UTC" });

export const dateOf = (minute: number) => new Date(Date.UTC(2025, 0, 1, 0, minute));
/** The day and the time as the sheet writes it, as `0:05`. */
export const dateText = (minute: number) => {
  const date = dateOf(minute);
  const past = String(date.getUTCMinutes()).padStart(2, "0");
  return `${day_format.format(date)}, ${date.getUTCHours()}:${past}`;
};
