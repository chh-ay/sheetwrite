import { beforeAll, describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import { formulaBarText } from "../src/cell-input.js";
import { initSheetwrite } from "../src/index.js";
import { numberLocale } from "../src/number-locales.js";
import { formatNumber } from "../src/number-texts.js";

// The engine's locale formatter reads the same table (number_locale_tests.rs).
const fixture = JSON.parse(
  readFileSync(new URL("../../../test/fixtures/number-locale-cases.json", import.meta.url), "utf8"),
) as {
  /**
   * Tag, decimal, group, date separator, short date, long time, four
   * `|`-joined name lists, and whether the formula bar shows a whole date's time.
   */
  locales: [
    string,
    string,
    string,
    string,
    string,
    string,
    string,
    string,
    string,
    string,
    boolean,
  ][];
  formulaBar: [string, number, string, string][];
  cases: [string, number, string, string][];
};

beforeAll(() => initSheetwrite());

describe("number locales", () => {
  it("carries the separators, short date, long time and names Excel shows in each locale", () => {
    for (const [
      tag,
      decimal,
      group,
      date_separator,
      short_date,
      long_time,
      months,
      month_abbreviations,
      days,
      day_abbreviations,
      whole_date_shows_time,
    ] of fixture.locales) {
      // The long date is `Intl`'s, not read off in Excel.
      const { longDate: _long_date, ...excel_parts } = numberLocale(tag);
      expect(excel_parts, tag).toEqual({
        decimal,
        group,
        dateSeparator: date_separator,
        shortDate: short_date,
        longTime: long_time,
        monthNames: months.split("|"),
        monthAbbreviations: month_abbreviations.split("|"),
        dayNames: days.split("|"),
        dayAbbreviations: day_abbreviations.split("|"),
        wholeDateShowsTime: whole_date_shows_time,
      });
    }
  });

  it("shows each case as Excel's cell does in its locale", () => {
    const differ = fixture.cases
      .map(([tag, value, code, expected]) => ({
        tag,
        value,
        code,
        expected,
        actual: formatNumber(value, code, tag),
      }))
      .filter(({ expected, actual }) => actual !== expected);
    expect(fixture.cases.length).toBeGreaterThan(1_000);
    expect(differ).toEqual([]);
  });

  it("writes the formula bar in the locale's short date, long time and decimal separator", () => {
    const differ = fixture.formulaBar
      .map(([tag, value, code, expected]) => ({
        tag,
        value,
        code,
        expected,
        // Null: the formula bar shows the number as stored.
        actual: formulaBarText(value, code, tag) ?? String(value),
      }))
      .filter(({ expected, actual }) => actual !== expected);
    expect(differ).toEqual([]);
  });
});
