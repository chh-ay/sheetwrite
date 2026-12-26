// The signs of a locale that TypeScript reads itself, before or without the
// engine. The engine has its own table of Excel's locales, with their names of
// months and days (`crates/engine/src/number_text/number_locale.rs`); both are checked
// against `test/fixtures/number-locale-cases.json`. Any other tag is read from
// `Intl` and passed to the engine whole.

/** The signs and codes of numbers and dates in a locale. */
export interface NumberLocale {
  readonly decimal: string;
  readonly group: string;
  /** What `/` in a date code writes (`.` in de-DE). */
  readonly dateSeparator: string;
  /** The short date as a format code with a four-digit year (`dd.mm.yyyy`). */
  readonly shortDate: string;
  /** The long time as a format code (`h:mm:ss AM/PM`, `hh:mm:ss`). */
  readonly longTime: string;
  /**
   * Whether the formula bar shows a whole date with its time, `00:00:00`
   * (`15.01.2026  00:00:00` in de-DE), where other locales show the date alone.
   */
  readonly wholeDateShowsTime: boolean;
}

/** US English: the default of every formatter. */
const US_NUMBER_LOCALE: NumberLocale = {
  decimal: ".",
  group: ",",
  dateSeparator: "/",
  shortDate: "m/d/yyyy",
  longTime: "h:mm:ss AM/PM",
  wholeDateShowsTime: false,
};

/** Excel's locales, which the engine knows itself. */
// Really wanted: the engine's functions for number formats show and read every text.
export const SLOP_EXCEL_LOCALES: Readonly<Record<string, NumberLocale>> = {
  "en-US": US_NUMBER_LOCALE,
  "en-GB": {
    decimal: ".",
    group: ",",
    dateSeparator: "/",
    shortDate: "dd/mm/yyyy",
    longTime: "hh:mm:ss",
    wholeDateShowsTime: false,
  },
  "de-DE": {
    decimal: ",",
    group: ".",
    dateSeparator: ".",
    shortDate: "dd.mm.yyyy",
    longTime: "hh:mm:ss",
    wholeDateShowsTime: true,
  },
  "fr-FR": {
    decimal: ",",
    group: " ",
    dateSeparator: "/",
    shortDate: "dd/mm/yyyy",
    longTime: "hh:mm:ss",
    wholeDateShowsTime: false,
  },
};

/** The locales read from `Intl`; a host uses a few, so the map stays small. */
const INTL_LOCALE_LIMIT = 32;
const intl_locales = new Map<string, NumberLocale>();

/** A date in January 2026 whose day is below 10, so a padded day shows. */
const SAMPLE_DATE = Date.UTC(2026, 0, 5);
const MONTHS = 12;
const DAYS = 7;
/** 4 January 2026 was a Sunday. */
const SUNDAY = Date.UTC(2026, 0, 4);
const DAY_MS = 86_400_000;

function intl_names(locale: string, field: "month" | "weekday", width: "long" | "short"): string[] {
  const names = new Intl.DateTimeFormat(locale, { timeZone: "UTC", [field]: width });
  return field === "month"
    ? Array.from({ length: MONTHS }, (_, month) => names.format(Date.UTC(2026, month, 1)))
    : Array.from({ length: DAYS }, (_, day) => names.format(SUNDAY + day * DAY_MS));
}

/** How `Intl` writes a short date in numbers, as a code with a four-digit year. */
function intl_short_date(locale: string): { shortDate: string; dateSeparator: string } {
  const parts = new Intl.DateTimeFormat(locale, {
    dateStyle: "short",
    timeZone: "UTC",
  }).formatToParts(SAMPLE_DATE);
  let order = "";
  let separator = "";
  let padded = false;
  for (const part of parts) {
    if (part.type === "day" || part.type === "month" || part.type === "year") {
      order += part.type[0];
      if (part.type === "day") padded = part.value.length === 2;
    } else if (part.type === "literal" && separator === "") {
      separator = part.value.trim();
    }
  }
  const sign = separator.length === 1 ? separator : "/";
  const day = padded ? "dd" : "d";
  const month = padded ? "mm" : "m";
  const short_date =
    order === "dmy"
      ? `${day}${sign}${month}${sign}yyyy`
      : order === "ymd"
        ? `yyyy${sign}${month}${sign}${day}`
        : `${month}${sign}${day}${sign}yyyy`;
  return { shortDate: short_date, dateSeparator: sign };
}

const LONG_DATE_CODES: Partial<Record<Intl.DateTimeFormatPartTypes, string>> = {
  weekday: "dddd",
  day: "d",
  year: "yyyy",
};

/** How `Intl` writes a full date, as a code; words such as `de` are quoted in it. */
function intl_long_date(locale: string): string {
  const format = new Intl.DateTimeFormat(locale, { dateStyle: "full", timeZone: "UTC" });
  return format
    .formatToParts(SAMPLE_DATE)
    .map(({ type, value }) => {
      if (type === "month") return /^\d+$/.test(value) ? "m" : "mmmm";
      if (type === "literal") return /\p{L}/u.test(value) ? `"${value}"` : value;
      return LONG_DATE_CODES[type] ?? "";
    })
    .join("");
}

function intl_locale(locale: string): NumberLocale {
  const number_parts = new Intl.NumberFormat(locale).formatToParts(12_345.6);
  const cycle = new Intl.DateTimeFormat(locale, { hour: "numeric" }).resolvedOptions().hourCycle;
  return {
    decimal: number_parts.find((part) => part.type === "decimal")?.value ?? ".",
    group: number_parts.find((part) => part.type === "group")?.value ?? ",",
    ...intl_short_date(locale),
    longTime: cycle === "h11" || cycle === "h12" ? "h:mm:ss AM/PM" : "hh:mm:ss",
    wholeDateShowsTime: false,
  };
}

/**
 * How `locale` shows numbers and dates: Excel's data for en-US, en-GB, de-DE
 * and fr-FR, else what `Intl` gives for the tag. US English when unset.
 *
 * @param locale - BCP 47 locale, such as a column's `numberLocale`.
 */
export function numberLocale(locale: string | undefined): NumberLocale {
  if (locale === undefined) return US_NUMBER_LOCALE;
  const excel = SLOP_EXCEL_LOCALES[locale];
  if (excel !== undefined) return excel;
  let found = intl_locales.get(locale);
  if (found === undefined) {
    found = intl_locale(locale);
    if (intl_locales.size >= INTL_LOCALE_LIMIT) intl_locales.clear();
    intl_locales.set(locale, found);
  }
  return found;
}

/** The currency signs of regions that use neither `$` nor `€`, which every locale reads. */
const REGION_CURRENCY_SIGNS: Readonly<Record<string, string>> = {
  BD: "৳",
  BR: "R$",
  CH: "CHF",
  CN: "¥",
  CZ: "Kč",
  DK: "kr",
  GB: "£",
  HU: "Ft",
  ID: "Rp",
  IL: "₪",
  IN: "₹",
  JP: "¥",
  KR: "₩",
  KZ: "₸",
  LI: "CHF",
  MY: "RM",
  NG: "₦",
  NO: "kr",
  PH: "₱",
  PK: "Rs",
  PL: "zł",
  RO: "lei",
  RU: "₽",
  SE: "kr",
  TH: "฿",
  TR: "₺",
  UA: "₴",
  VN: "₫",
  ZA: "R",
};

/** The sign of the currency of a locale's region, such as `£` or `kr`; empty for `$` and `€`. */
function currency_sign(locale: string): string {
  const { region } = new Intl.Locale(locale).maximize();
  return (region && REGION_CURRENCY_SIGNS[region]) ?? "";
}

// Really wanted: a locale passed to the engine once, as a value with named fields.
/**
 * The parts of `locales` as the engine takes them, in the order of its
 * `LOCALE_FIELDS`. Excel's own are left out: the engine knows them.
 */
export function slopPackedNumberLocales(locales: Iterable<string>): string[] {
  const packed: string[] = [];
  for (const locale of locales) {
    if (SLOP_EXCEL_LOCALES[locale] !== undefined) continue;
    const shown = numberLocale(locale);
    packed.push(
      locale,
      shown.decimal,
      shown.group,
      shown.dateSeparator,
      shown.shortDate,
      shown.longTime,
      shown.wholeDateShowsTime ? "1" : "",
      intl_long_date(locale),
      currency_sign(locale),
      ...intl_names(locale, "month", "long"),
      ...intl_names(locale, "month", "short"),
      ...intl_names(locale, "weekday", "long"),
      ...intl_names(locale, "weekday", "short"),
    );
  }
  return packed;
}

/**
 * The number format of a short date in `locale`, with a four-digit year, as
 * a date typed into a General cell gets it: `m/d/yyyy` in US English, which
 * is also the default, and `dd.mm.yyyy` in de-DE.
 *
 * @param locale - BCP 47 locale, such as a column's `numberLocale`.
 */
export function shortDateFormat(locale?: string): string {
  return numberLocale(locale).shortDate;
}
