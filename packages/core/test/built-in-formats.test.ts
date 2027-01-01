import { beforeAll, expect, test } from "bun:test";

import { formatCode } from "../src/cell-look.js";
import { initSheetwrite } from "../src/grid.js";
import { formatNumber } from "../src/number-texts.js";

beforeAll(() => initSheetwrite());

/**
 * Recorded in Excel 16.0 (English, US) from a file that holds only the numbers: the code, and what
 * it shows for 46380.604326 and -1234.567. A date can't be negative, so Excel shows `###` there.
 * The spaces that fill a cell up to its width are left out: a text alone has no width.
 */
test.each<[number: number, code: string, date: string, negative: string | null]>([
  [0, "General", "46380.60433", "-1234.567"],
  [1, "0", "46381", "-1235"],
  [2, "0.00", "46380.60", "-1234.57"],
  [3, "#,##0", "46,381", "-1,235"],
  [4, "#,##0.00", "46,380.60", "-1,234.57"],
  [5, "$#,##0_);($#,##0)", "$46,381 ", "($1,235)"],
  [6, "$#,##0_);[Red]($#,##0)", "$46,381 ", "($1,235)"],
  [7, "$#,##0.00_);($#,##0.00)", "$46,380.60 ", "($1,234.57)"],
  [8, "$#,##0.00_);[Red]($#,##0.00)", "$46,380.60 ", "($1,234.57)"],
  [9, "0%", "4638060%", "-123457%"],
  [10, "0.00%", "4638060.43%", "-123456.70%"],
  [11, "0.00E+00", "4.64E+04", "-1.23E+03"],
  [12, "# ?/?", "46380 3/5", "-1234 4/7"],
  [13, "# ??/??", "46380 55/91", "-1234 55/97"],
  [14, "m/d/yyyy", "12/24/2026", null],
  [15, "d-mmm-yy", "24-Dec-26", null],
  [16, "d-mmm", "24-Dec", null],
  [17, "mmm-yy", "Dec-26", null],
  [18, "h:mm AM/PM", "2:30 PM", null],
  [19, "h:mm:ss AM/PM", "2:30:14 PM", null],
  [20, "h:mm", "14:30", null],
  [21, "h:mm:ss", "14:30:14", null],
  [22, "m/d/yyyy h:mm", "12/24/2026 14:30", null],
  ...[27, 28, 29, 30, 31, 36, 50, 51, 52, 53, 54, 55, 56, 57, 58].map(
    (number): [number, string, string, null] => [number, "m/d/yyyy", "12/24/2026", null],
  ),
  ...[32, 33, 34, 35].map((number): [number, string, string, null] => [
    number,
    "h:mm:ss",
    "14:30:14",
    null,
  ]),
  [37, "#,##0_);(#,##0)", "46,381 ", "(1,235)"],
  [38, "#,##0_);[Red](#,##0)", "46,381 ", "(1,235)"],
  [39, "#,##0.00_);(#,##0.00)", "46,380.60 ", "(1,234.57)"],
  [40, "#,##0.00_);[Red](#,##0.00)", "46,380.60 ", "(1,234.57)"],
  [41, '_(* #,##0_);_(* (#,##0);_(* "-"_);_(@_)', " 46,381 ", " (1,235)"],
  [42, '_($* #,##0_);_($* (#,##0);_($* "-"_);_(@_)', " $46,381 ", " $(1,235)"],
  [43, '_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)', " 46,380.60 ", " (1,234.57)"],
  [44, '_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)', " $46,380.60 ", " $(1,234.57)"],
  [45, "mm:ss", "30:14", null],
  [46, "[h]:mm:ss", "1113134:30:14", null],
  [47, "mm:ss.0", "30:13.8", null],
  [48, "##0.0E+0", "46.4E+3", "-1.2E+3"],
  [49, "@", "46380.60433", "-1234.567"],
])("built-in number format %d is Excel's %s", (number, code, date, negative) => {
  const text_of = (value: number) => formatNumber(value, code, undefined).replaceAll(/ +/g, " ");

  expect(formatCode({ builtIn: number })).toBe(code);
  expect(text_of(46380.604326)).toBe(date);
  if (negative !== null) expect(text_of(-1234.567)).toBe(negative);
});
