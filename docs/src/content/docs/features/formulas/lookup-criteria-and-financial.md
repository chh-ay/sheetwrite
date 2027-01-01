---
title: Lookup, criteria, and financial formulas
description: Find values with the lookup functions, add up or count the cells that match, and calculate cash flows, with the rules for range sizes and errors.
menu: Lookup, criteria and financial rules
order: 70
icon: filter
---

Lookup functions find a value in a range, criteria functions such as `SUMIF` add up or count the cells that match a condition, and financial functions calculate loan payments, interest and cash flows. This example sums the amounts whose key is greater than 1:

```ts prelude="core" partial="requires an initialized grid with the inputs shown below" title="Sum matching amounts"
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 2 },
      value: { kind: "formula", src: "=SUMIF(A1:A3,\">1\",B1:B3)" } },
  ],
});
```

<div class="sw-grid-result" data-caption="Result: C1 adds B2 and B3 because A2 and A3 exceed 1">

| 1 | 10 | **50** |
| --- | --- | --- |
| 2 | 20 | |
| 3 | 30 | |

</div>

[Try it live — formula showcase](/showcases/formulas/). Edit a formula to try this example.

<details>
<summary>Full setup</summary>

```ts compile title="Sum matching amounts in a grid"
import { createGrid } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const grid = await createGrid(host, {
  workbook: {
    activeSheet: "sheet1",
    sheets: [{
      id: "sheet1", name: "Sheet1", rowCount: 3,
      columns: [
        { key: "a", header: "A", width: 120 },
        { key: "b", header: "B", width: 120 },
        { key: "result", header: "Result", width: 120 },
      ],
    }],
  },
  data: { rowCount: 3, columns: { a: [1, 2, 3], b: [10, 20, 30], result: [null, null, null] } },
});

grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 2 },
      value: { kind: "formula", src: "=SUMIF(A1:A3,\">1\",B1:B3)" } },
  ],
});
```

</details>

## Criteria semantics and shapes

A criteria function checks each row against every criteria pair, and uses only the rows that meet all of them:

```formula partial="formula examples" title="Sum the East rows above 10"
=SUMIFS(C1:C4,A1:A4,"East",B1:B4,">10")
```

| Row | A | B | C |
| --- | --- | ---: | ---: |
| 1 | East | 12 | 100 |
| 2 | West | 40 | 200 |
| 3 | East | 8 | 300 |
| 4 | East | 30 | 400 |

Rows 1 and 4 meet both criteria, so the result is C1 + C4: 100 + 400 = 500. Row 2 is West and row 3 has 8, so both are skipped. The two criteria ranges and the sum range have the same shape, four rows by one column.

Criteria strings may begin with `=`, `<>`, `<`, `<=`, `>`, or `>=`. Plain numeric and boolean operands (`5`, `1e3`, `TRUE`) are parsed before text comparison; other text, such as `1,000`, compares as text. Plain text comparisons are case-insensitive and follow [Excel's order of texts](#order-of-texts). `*` matches zero or more characters, `?` matches one UTF-16 unit, so an emoji takes `??`, and `~` escapes the next `*`, `?` or `~`. Wildcards apply to equality/inequality text criteria. Criteria, `XLOOKUP` and `XMATCH` match mode 2, exact `MATCH`, `VLOOKUP` and `HLOOKUP`, and `SEARCH` use the same wildcard rule: case folds one character at a time, so `?` matches `İ` and `CAFÉ` matches `café`, and an empty cell, a number or a logical value matches no pattern, not even `*`. As in Excel, `~` reads differently in lookups and `SEARCH`: there it makes any next character literal (`x~y` finds `xy`) and a final `~` is dropped, while criteria keep a `~` before anything other than `*`, `?` or `~`. `MATCH`, `VLOOKUP` and `HLOOKUP` treat a value with `*`, `?` or `~` as a pattern only in exact match; their approximate match compares it as plain text. Criteria are parsed once per formula evaluation, not once per cell.

Shapes are exact row-by-column dimensions; equal cell counts with different dimensions do not match:

- `COUNTIF(criteria_range, criterion)` accepts one matrix and one scalar criterion.
- `COUNTIFS(criteria_range1, criterion1, …)` requires one or more range/criterion pairs. Every criteria range must have exactly the shape of the first.
- `SUMIF(criteria_range, criterion, [value_range])` and `AVERAGEIF(...)` use `criteria_range` as the value range when the third argument is omitted. When supplied, they read as many cells as `criteria_range` has, starting at the top-left cell of `value_range`, as Excel does: `=SUMIF(A1:A3,">0",B1)` sums `B1:B3`.
- `SUMIFS(value_range, criteria_range1, criterion1, …)`, `AVERAGEIFS`, `MAXIFS`, and `MINIFS` require one or more pairs after the value range. Every criteria range must exactly match the value range.

A mismatch or malformed pair list returns `#VALUE!`. Matching result-range errors propagate. Text, booleans, and blanks in a numeric result range are ignored. A criteria sum with no numeric matches is `0`; an average is `#DIV/0!`; `MAXIFS`/`MINIFS` return `0`.

## SUMPRODUCT and SUBTOTAL

`SUMPRODUCT(array1, [array2, …])` requires at least one argument. Every argument must have the same exact row-by-column shape; a scalar is a 1×1 shape, and a dimensional mismatch returns `#VALUE!`. It multiplies corresponding cells and sums the products. Text, booleans, and blanks reached through ranges contribute zero; directly supplied numeric text and booleans use ordinary scalar numeric coercion. Errors propagate, and a non-finite product or total returns `#NUM!`.

`SUBTOTAL(function_number, reference1, [reference2, …])` accepts codes `1`–`11` and `101`–`111` for `AVERAGE`, `COUNT`, `COUNTA`, `MAX`, `MIN`, `PRODUCT`, `STDEV.S`, `STDEV.P`, `SUM`, `VAR.S`, and `VAR.P`, in that order. It accepts up to 253 reference arguments and uses the range coercion and error rules of the selected function. As in Excel, all codes skip the rows that a filter hides, and codes `101`–`111` also skip the rows that you hide and the rows of a collapsed row group. All codes skip cells whose formula calls `SUBTOTAL` or `AGGREGATE`, so a subtotal is not counted two times. The function does not read a skipped cell, so an error in a skipped cell does not change the result. Hidden columns do not change the result. When the hidden rows of a sheet change, only the `SUBTOTAL` and `AGGREGATE` formulas that read that sheet, and the formulas that use their results, calculate again.

## Financial functions

`PV`, `FV`, `PMT`, `NPV`, `IRR`, `RATE`, `IPMT`, and `PPMT` calculate with ordinary JavaScript numbers (64-bit floating point), use Excel's defaults for omitted arguments, and return an error for inputs outside their range. `NPV` discounts its first cash flow at period 1 and adds the discounted values with extra care for rounding error. Range cash flows ignore text and blanks; errors propagate.

`IRR` requires at least one positive and one negative cash flow. `IRR` and `RATE` search from the caller's guess (default `0.1`) with the secant method, as Excel does, in at most 200 steps. When `IRR` finds no rate from the guess, it searches a second time, starting from a loss of about 9% per period. The same inputs always give the same result, on any machine.

When several rates fit, the guess decides which one you get. When the search finds none, the result is `#NUM!`, even if a rate exists. That can happen after a heavy loss, as in `=IRR({-2753,-351,119})`, where Excel shows `#NUM!`, too. With hundreds of payments and a guess far above the rate, `IRR` can also return `#DIV/0!`; give a guess near the rate that you expect.

## Lookup semantics

- `INDEX(range, row, [column], [area_num])` uses 1-based indices. A zero row returns the whole column, and a zero column returns the whole row, as an array that spills. An index rounds down, and a negative one returns `#VALUE!`, as in Excel. Without `column`, a range of several rows and columns returns `#REF!`, and a table that a formula calculates gives the whole row, as in `=INDEX({1,2;3,4},2)`. `area_num` selects an area of a union, such as `=INDEX((A1:B2,D1:E2),1,1,2)`; an `area_num` after the last area returns `#REF!`.
- `MATCH(key, range, 0)` is exact. Match type `1` returns the largest value less than or equal to the key from ascending data. `-1` returns the smallest value greater than or equal to the key from descending data. Of any other match type only the sign counts. In unsorted data both find what Excel finds, which may be the wrong row.
- `VLOOKUP`/`HLOOKUP` use exact matching when the final argument is false. The omitted/true mode uses correctly ordered approximate data and returns the largest value less than or equal to the key.
- `XLOOKUP` supports exact, next-smaller (`-1`), next-larger (`1`), wildcard (`2`), and regular expression (`3`) match modes; forward/reverse and ordered binary-search modes are accepted. `if_not_found` is optional. If it is omitted—including via an interior empty argument—the result is `#N/A`.

Lookups pass over errors in the list, as in Excel: `=MATCH(5,{1;#N/A;3;4;5},0)` is 5. An error in the result range shows only when the match is in its row.

## Order of texts

Sorts, `<`, `>`, `SORT`, `MATCH` and the other lookups put texts in the order Excel does:

- Letters decide first: `cote`, `côte`, `coter`. Accents decide only between texts with the same letters. Case never decides.
- Hyphens and apostrophes decide last: `coop`, `co-op`, `cop`.
- Some characters read as several letters: `ß` as `ss`, `æ` as `ae`, `ﬁ` as `fi`.

`=`, `XLOOKUP`, `XMATCH`, `COUNTIF`, `SUMIFS`, `UNIQUE` and `GROUPBY` call `straße` and `strasse` equal, and so are the two ways to write `é`. `MATCH` and `VLOOKUP` with an exact match, wildcards and pivot groups ignore only case, as in Excel.

Characters of rare scripts, phonetic letters and duplicate ideographs sort by their character code.
