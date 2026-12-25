import { beforeAll, describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

import { formulaBarText } from "../src/cell-input.js";
import { initSheetwrite } from "../src/index.js";
import { numberLocale, SLOP_EXCEL_LOCALES } from "../src/number-locales.js";
import { formatNumber, numberFormatTexts, NumberTextRequest } from "../src/number-texts.js";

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
  it("carries the separators, short date and long time Excel shows in each locale", () => {
    // The engine's list has the same tags, or it would show US English for one.
    expect(Object.keys(SLOP_EXCEL_LOCALES)).toEqual(fixture.locales.map(([tag]) => tag));
    for (const [
      tag,
      decimal,
      group,
      date_separator,
      short_date,
      long_time,
      ,
      ,
      ,
      ,
      whole_date_shows_time,
    ] of fixture.locales) {
      expect(numberLocale(tag), tag).toEqual({
        decimal,
        group,
        dateSeparator: date_separator,
        shortDate: short_date,
        longTime: long_time,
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

  it("keeps showing a language right after a tag that is no language", () => {
    const show = (tags: string[]) => {
      const request = new NumberTextRequest();
      for (const tag of tags) request.add(1234.5, numberFormatTexts("#,##0.00", tag));
      return request.read().map(({ text }) => text);
    };

    for (let attempt = 0; attempt < 2; attempt++) {
      expect(() => show(["it-IT", "not a tag"])).toThrow(RangeError);
    }
    expect(show(["it-IT", "de-DE"])).toEqual(["1.234,50", "1.234,50"]);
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
