import type { ChartAxis, ChartSeriesView } from "@sheetwrite/core";
import { dateToSerial, numberFormatDateKind, serialToDate } from "@sheetwrite/core/codec";

/** The base unit of a date axis: Format Axis › Axis Options › Base Unit. */
export type DateUnit = "days" | "months" | "years";

/** A date axis: each category's slot, the slot count, the base unit and each slot's label. */
export interface DateSlots {
  readonly positions: readonly number[];
  readonly count: number;
  readonly unit: DateUnit;
  readonly labels: readonly string[];
}

/** Past this many slots, a date axis is drawn as a text axis, as its bars would be too thin to see. */
const MAX_DATE_SLOTS = 10_000;
const MONTHS_PER_YEAR = 12;
/** Consecutive dates closer than this many days make a day-based axis. */
const SHORTEST_MONTH_DAYS = 28;

/**
 * The date axis of `series`' first `count` categories, or null for a text
 * axis. As in Excel 16.0.20625, an Automatic axis is a date axis when every
 * category is a number in a date format; Axis Type › Date axis forces one and
 * Text axis prevents it. The base unit is days unless all dates share a day
 * of the month (months) or a day of the year (years) and lie at least a month
 * (a year) apart. `label` formats a slot's serial date.
 */
export function dateSlots(
  series: readonly ChartSeriesView[],
  count: number,
  axis: Readonly<ChartAxis> | undefined,
  label: (serial: number, format: string | null) => string,
): DateSlots | null {
  if (axis?.type === "text" || count === 0) return null;
  const source = series.find((entry) => entry.categories.length > 0);
  if (!source || source.categoryLevels.length > 0) return null;
  const format = source.categoryFormats.find((code) => code !== null) ?? null;
  if (axis?.type !== "date" && numberFormatDateKind(format ?? undefined) !== "date") return null;

  const serials: number[] = [];
  for (const category of source.categories.slice(0, count)) {
    if (typeof category !== "number" || !Number.isFinite(category)) return null;
    serials.push(Math.floor(category));
  }
  const dates = serials.map(serialToDate);
  const unit = base_unit(serials, dates);
  const [first] = dates;
  if (!first) return null;
  const month_of = (date: Date) => date.getUTCFullYear() * MONTHS_PER_YEAR + date.getUTCMonth();
  const min_serial = Math.min(...serials);
  const first_month = Math.min(...dates.map(month_of));
  const first_year = Math.min(...dates.map((date) => date.getUTCFullYear()));
  const position = (date: Date, serial: number): number =>
    unit === "days"
      ? serial - min_serial
      : unit === "months"
        ? month_of(date) - first_month
        : date.getUTCFullYear() - first_year;
  const positions = dates.map((date, index) => position(date, serials[index] ?? 0));
  const slots = Math.max(...positions) + 1;
  if (slots > MAX_DATE_SLOTS) return null;

  const day = first.getUTCDate();
  const month = first.getUTCMonth();
  const labels = Array.from({ length: slots }, (_, slot) => {
    const serial =
      unit === "days"
        ? min_serial + slot
        : unit === "months"
          ? dateToSerial(
              new Date(
                Date.UTC(
                  Math.floor((first_month + slot) / MONTHS_PER_YEAR),
                  (first_month + slot) % MONTHS_PER_YEAR,
                  day,
                ),
              ),
            )
          : dateToSerial(new Date(Date.UTC(first_year + slot, month, day)));
    return label(serial, format);
  });
  return { positions, count: slots, unit, labels };
}

/** The base unit Excel picks for `dates`: the coarsest unit that still separates them. */
function base_unit(serials: readonly number[], dates: readonly Date[]): DateUnit {
  const sorted = [...new Set(serials)].sort((left, right) => left - right);
  let shortest = Number.POSITIVE_INFINITY;
  for (let index = 1; index < sorted.length; index += 1) {
    shortest = Math.min(shortest, (sorted[index] ?? 0) - (sorted[index - 1] ?? 0));
  }
  if (shortest < SHORTEST_MONTH_DAYS) return "days";
  const same_day = dates.every((date) => date.getUTCDate() === dates[0]?.getUTCDate());
  if (!same_day) return "days";
  const same_month = dates.every((date) => date.getUTCMonth() === dates[0]?.getUTCMonth());
  return same_month ? "years" : "months";
}
