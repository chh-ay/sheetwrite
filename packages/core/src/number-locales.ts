// What a locale changes when a number or a date is shown: separators, the
// names of months and days, the short date and the long time. For the locales
// below these are Excel's own, read off in Excel 16.0 desktop with Windows set
// to each region: Excel takes them from Windows, not from ICU, so they differ
// from `Intl` (fr-FR groups digits with a space and abbreviates January as
// `janv`). Any other tag is read from `Intl`. The cases these produce are in
// `test/fixtures/number-locale-cases.json`, which the engine's locale
// formatter reads too.

/** The parts of showing numbers and dates that differ by locale. */
export interface NumberLocale {
  readonly decimal: string;
  readonly group: string;
  /** What `/` in a date code writes (`.` in de-DE). */
  readonly dateSeparator: string;
  /** The short date as a format code with a four-digit year (`dd.mm.yyyy`). */
  readonly shortDate: string;
  /** The long time as a format code (`h:mm:ss AM/PM`, `hh:mm:ss`). */
  readonly longTime: string;
  /** The long date as a format code (`dddd, mmmm d, yyyy`), from `Intl` for every locale. */
  readonly longDate: string;
  readonly monthNames: readonly string[];
  readonly monthAbbreviations: readonly string[];
  /** From Sunday. */
  readonly dayNames: readonly string[];
  /** From Sunday. */
  readonly dayAbbreviations: readonly string[];
  /**
   * Whether the formula bar shows a whole date with its time, `00:00:00`
   * (`15.01.2026  00:00:00` in de-DE), where other locales show the date alone.
   */
  readonly wholeDateShowsTime: boolean;
}

const ENGLISH_NAMES = {
  monthNames: [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
  ],
  monthAbbreviations: [
    "Jan",
    "Feb",
    "Mar",
    "Apr",
    "May",
    "Jun",
    "Jul",
    "Aug",
    "Sep",
    "Oct",
    "Nov",
    "Dec",
  ],
  dayNames: ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
  dayAbbreviations: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
} as const;

/** US English: the default of every formatter. */
const US_NUMBER_LOCALE: NumberLocale = {
  decimal: ".",
  group: ",",
  dateSeparator: "/",
  shortDate: "m/d/yyyy",
  longTime: "h:mm:ss AM/PM",
  longDate: "dddd, mmmm d, yyyy",
  ...ENGLISH_NAMES,
  wholeDateShowsTime: false,
};

/** Excel's data for the locales it was read off in. */
const EXCEL_NUMBER_LOCALES: Readonly<Record<string, NumberLocale>> = {
  "en-US": US_NUMBER_LOCALE,
  "en-GB": {
    decimal: ".",
    group: ",",
    dateSeparator: "/",
    shortDate: "dd/mm/yyyy",
    longTime: "hh:mm:ss",
    longDate: "dddd, d mmmm yyyy",
    ...ENGLISH_NAMES,
    wholeDateShowsTime: false,
  },
  "de-DE": {
    decimal: ",",
    group: ".",
    dateSeparator: ".",
    shortDate: "dd.mm.yyyy",
    longTime: "hh:mm:ss",
    longDate: "dddd, d. mmmm yyyy",
    monthNames: [
      "Januar",
      "Februar",
      "März",
      "April",
      "Mai",
      "Juni",
      "Juli",
      "August",
      "September",
      "Oktober",
      "November",
      "Dezember",
    ],
    monthAbbreviations: [
      "Jan",
      "Feb",
      "Mrz",
      "Apr",
      "Mai",
      "Jun",
      "Jul",
      "Aug",
      "Sep",
      "Okt",
      "Nov",
      "Dez",
    ],
    dayNames: ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"],
    dayAbbreviations: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
    wholeDateShowsTime: true,
  },
  "fr-FR": {
    decimal: ",",
    group: " ",
    dateSeparator: "/",
    shortDate: "dd/mm/yyyy",
    longTime: "hh:mm:ss",
    longDate: "dddd d mmmm yyyy",
    monthNames: [
      "janvier",
      "février",
      "mars",
      "avril",
      "mai",
      "juin",
      "juillet",
      "août",
      "septembre",
      "octobre",
      "novembre",
      "décembre",
    ],
    monthAbbreviations: [
      "janv",
      "févr",
      "mars",
      "avr",
      "mai",
      "juin",
      "juil",
      "août",
      "sept",
      "oct",
      "nov",
      "déc",
    ],
    dayNames: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
    dayAbbreviations: ["dim", "lun", "mar", "mer", "jeu", "ven", "sam"],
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
    longDate: intl_long_date(locale),
    monthNames: intl_names(locale, "month", "long"),
    monthAbbreviations: intl_names(locale, "month", "short"),
    dayNames: intl_names(locale, "weekday", "long"),
    dayAbbreviations: intl_names(locale, "weekday", "short"),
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
  const excel = EXCEL_NUMBER_LOCALES[locale];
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

/** The locales a code can name by a Windows ID, such as `[$-407]` for German names. */
export const NAMED_LOCALES: readonly string[] = Object.keys(EXCEL_NUMBER_LOCALES);

/** `locale` as the engine takes it: its tag and parts, in the order of `LOCALE_FIELDS`. */
export function packedNumberLocale(locale: string): readonly string[] {
  const shown = numberLocale(locale);
  return [
    locale,
    shown.decimal,
    shown.group,
    shown.dateSeparator,
    shown.shortDate,
    shown.longTime,
    shown.wholeDateShowsTime ? "1" : "",
    shown.longDate,
    currency_sign(locale),
    ...shown.monthNames,
    ...shown.monthAbbreviations,
    ...shown.dayNames,
    ...shown.dayAbbreviations,
  ];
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
