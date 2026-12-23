// Excel/Sheets-style date serials: a date is a plain number — whole days with
// the fractional part carrying the time of day. Dates therefore live in
// ordinary number cells, so sorting, filtering, and aggregation work on their
// numeric values; rendering (a date `numberFormat`) and input parsing interpret
// those values as dates.
//
// Excel's 1900 date system treats serial 60 as the non-existent 1900-02-29.
// Real JavaScript Dates before 1900-03-01 use days since 1899-12-31; dates on or
// after that cutoff receive one extra serial day. A JavaScript Date cannot hold
// 1900-02-29, so `serialToDate(60)` returns 1900-02-28; the renderer replaces
// its day of the month with 29 and input parsing maps 1900-02-29 to serial 60.
// Excel's weekdays count every serial, the fictional day included, so weekday
// names come from `serialToWeekdayDate` instead.
//
// Calendar construction and access use UTC (`Date.UTC` / `getUTC*`) so host
// timezone offsets never shift calendar dates.

/** Real-date base used before Excel's synthetic leap day. */
const EPOCH_MS = Date.UTC(1899, 11, 31);
const LEAP_BUG_CUTOFF_MS = Date.UTC(1900, 2, 1);
const MS_PER_DAY = 86_400_000;
const MS_PER_MINUTE = 60_000;

/**
 * Excel's serial for 29 February 1900, a day that never existed. Excel counts it
 * so its serials match Lotus 1-2-3, and its weekday is a Wednesday.
 */
export const FICTIONAL_LEAP_DAY_SERIAL = 60;

/**
 * Convert a real UTC `Date` to the Excel 1900-system serial. It is the inverse
 * of {@link serialToDate} except for synthetic serial 60, which JavaScript
 * cannot represent as a Date. Construct calendar dates with `Date.UTC(...)`
 * to avoid host-timezone shifts.
 *
 * @param date - The moment to convert, read in UTC.
 * @returns The serial: 1 is 1900-01-01, and the fraction is the time of day.
 */
export function dateToSerial(date: Date): number {
  const milliseconds = date.getTime();
  const leap_day = milliseconds >= LEAP_BUG_CUTOFF_MS ? MS_PER_DAY : 0;

  // Whole milliseconds, so only the division rounds, as in the engine's clock.
  return (milliseconds - EPOCH_MS + leap_day) / MS_PER_DAY;
}

/**
 * What a wall clock in the user's time zone shows at `instant`, as a serial: the
 * value of `NOW()`. The engine converts its own clock the same way.
 */
export function wallClockSerial(instant: Date): number {
  const offset = instant.getTimezoneOffset() * MS_PER_MINUTE;

  return dateToSerial(new Date(instant.getTime() - offset));
}

/**
 * Convert a date serial back to a `Date`. Read the result with the UTC accessors
 * (`getUTCFullYear`, `getUTCMonth`, …) — which is what the renderer does — so the
 * calendar fields are stable regardless of the host time zone.
 *
 * @param serial - Excel 1900-system date serial; the fraction is the time of day.
 * @returns The date, in UTC.
 */
export function serialToDate(serial: number): Date {
  const real_serial = serial >= FICTIONAL_LEAP_DAY_SERIAL ? serial - 1 : serial;
  return new Date(EPOCH_MS + real_serial * MS_PER_DAY);
}

/**
 * Return a UTC `Date` whose weekday is Excel's weekday for a serial. Excel counts
 * weekdays through its fictional 29 February 1900 (serial 1 is a Sunday), so the
 * serial maps to days since 1899-12-31 with no leap-day correction. For serials
 * before 60 the weekday is one day earlier than the real date's; for serial 60
 * and later it is the real date's. Only the weekday of the result is meaningful.
 */
export function serialToWeekdayDate(serial: number): Date {
  return new Date(EPOCH_MS + (serial - 1) * MS_PER_DAY);
}

/**
 * Build a serial from calendar/time components, returning `null` when they do not
 * form a date. Excel's fictional 29 February 1900 maps to serial 60. Other
 * overflow (e.g. Feb 30, month 13) is rejected by round-tripping the components
 * through `Date.UTC` and checking they survive normalization; this also rejects
 * two-digit years, since `Date.UTC` would remap 0–99 into 1900–1999.
 */
export function componentsToSerial(
  year: number,
  month: number,
  day: number,
  hour: number,
  minute: number,
  second: number,
): number | null {
  if (month < 1 || month > 12) return null;
  if (day < 1 || day > 31) return null;
  if (hour > 23 || minute > 59 || second > 59) return null;

  if (year === 1900 && month === 2 && day === 29) {
    return FICTIONAL_LEAP_DAY_SERIAL + (hour * 3600 + minute * 60 + second) / 86_400;
  }

  const ms = Date.UTC(year, month - 1, day, hour, minute, second);
  const check = new Date(ms);
  if (
    check.getUTCFullYear() !== year ||
    check.getUTCMonth() !== month - 1 ||
    check.getUTCDate() !== day
  ) {
    return null;
  }

  return dateToSerial(new Date(ms));
}
