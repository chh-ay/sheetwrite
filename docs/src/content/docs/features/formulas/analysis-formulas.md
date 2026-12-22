---
title: Analysis formulas
description: "Summarize, forecast and clean data with Sheetwrite's analysis functions, from GROUPBY and LAMBDA to regression and finance, with a worked example for each."
---

Use `MAP` with a `LAMBDA` to calculate one result for each input value.

```ts prelude="core" partial="requires an initialized grid with the inputs shown below" title="Map values with LAMBDA"
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 },
      value: { kind: "formula", src: "=MAP({1;2;3},LAMBDA(x,x*2))" } },
  ],
});
```

<div class="sw-grid-result" data-caption="Result: A1 anchors the three doubled values">

| **2** |
| --- |
| **4** |
| **6** |

</div>

[Try it live — formula showcase](/showcases/formulas/). Edit a formula to try this example.

<details>
<summary>Full setup</summary>

```ts compile title="Map values with LAMBDA in a grid"
import { createGrid, initSheetwrite } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

await initSheetwrite();
const grid = createGrid(host, {
  workbook: {
    activeSheet: "sheet1",
    sheets: [{
      id: "sheet1", name: "Sheet1", rowCount: 3,
      columns: [
        { key: "result", header: "Result", type: "number", width: 120 },
      ],
    }],
  },
  data: { rowCount: 3, columns: { result: [null, null, null] } },
});

grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 0 },
      value: { kind: "formula", src: "=MAP({1;2;3},LAMBDA(x,x*2))" } },
  ],
});
```

</details>

The formula engine, `@sheetwrite/wasm`, has the analysis functions: grouping
and pivot tables, `LAMBDA` helpers, statistics, regression, distributions,
finance, dates, text and regex, reshaping, database functions, and matrices.
This guide shows one task for each group of functions. The
[function reference](/docs/reference/formula-functions/) lists every
function and its syntax. The
[formulas guide](/docs/features/formulas/authoring-and-references/) explains syntax, references and errors,
and [Dynamic arrays and spills](/docs/features/formulas/dynamic-arrays-and-spills/) explains spills. To see these functions recalculate live over 20,000 orders, open the
[formula analysis showcase](/showcases/formulas/).

## When the functions load

These functions are in parts of the engine that [load on demand](/docs/start/engine-families/),
called engine families, the first time a formula needs them. Until its family arrives, a
formula shows `#GETTING_DATA`, then calculates. To have families ready before the
first grid, preload them:

```ts prelude="core" partial="requires surrounding host state" title="Load the analysis families with the engine"
import { initSheetwrite } from "@sheetwrite/core";

await initSheetwrite({ engine: { preload: ["array", "lambda", "stats", "finance"] } });
```

## The example data

All examples use this sheet of 12 orders in `A1:G12`. Column E holds
`Units × Price`, and column F holds order dates.

| Row | A Region | B Product | C Units | D Price | E Revenue | F Date | G Note |
| --- | --- | --- | ---: | ---: | ---: | --- | --- |
| 1 | North | Desk | 4 | 250 | 1,000 | 2026-01-05 | Ref INV-1042; ship by Friday |
| 2 | South | Chair | 10 | 80 | 800 | 2026-01-09 | Ref INV-1043; gift wrap |
| 3 | North | Chair | 6 | 80 | 480 | 2026-01-14 | Ref INV-1044 |
| 4 | East | Desk | 2 | 250 | 500 | 2026-01-20 | Ref INV-1045; call 555-0142 |
| 5 | South | Lamp | 15 | 30 | 450 | 2026-02-02 | Ref INV-1046 |
| 6 | East | Lamp | 8 | 30 | 240 | 2026-02-06 | Ref INV-1047; ship by Monday |
| 7 | North | Lamp | 12 | 30 | 360 | 2026-02-11 | Ref INV-1048 |
| 8 | South | Desk | 3 | 250 | 750 | 2026-02-17 | Ref INV-1049 |
| 9 | East | Chair | 7 | 80 | 560 | 2026-02-23 | Ref INV-1050; call 555-0187 |
| 10 | North | Desk | 5 | 250 | 1,250 | 2026-03-03 | Ref INV-1051 |
| 11 | South | Chair | 9 | 80 | 720 | 2026-03-10 | Ref INV-1052 |
| 12 | East | Desk | 1 | 250 | 250 | 2026-03-16 | Ref INV-1053; gift wrap |

Cash flows for the finance examples are in `H1:I4`: −10,000 on 2026-01-01,
2,500 on 2026-04-01, 4,200 on 2026-09-01, and 6,000 on 2026-12-31.

Every result below is a calculated engine result. Results that spill are shown as
the cells they fill.

## Summarize: GROUPBY, PIVOTBY, PERCENTOF

`GROUPBY` groups rows by one or more key columns and aggregates the values. It
adds a total row by default.

```formula partial="formula examples" title="Revenue by region"
=GROUPBY(A1:A12, E1:E12, SUM)
```

| Region | Revenue |
| --- | ---: |
| East | 1550 |
| North | 3090 |
| South | 2720 |
| Total | 7360 |

`PIVOTBY` adds column keys:

```formula partial="formula examples" title="Revenue by region and product"
=PIVOTBY(A1:A12, B1:B12, E1:E12, SUM)
```

| Region | Chair | Desk | Lamp | Total |
| --- | ---: | ---: | ---: | ---: |
| East | 560 | 750 | 240 | 1550 |
| North | 480 | 2250 | 360 | 3090 |
| South | 1520 | 750 | 450 | 2720 |
| Total | 2560 | 3750 | 1050 | 7360 |

As in Excel, a cell of the result that holds no label shows nothing: the corner
above the row labels when the source has no field headers, and the lower-level
labels of a total row. It holds empty text (`""`), not the 0 an empty spilled
element shows.

The optional arguments control headers, totals, and sort order. `PERCENTOF` as
the function gives each group's share, and a `LAMBDA` can be the function:

| Formula | Result |
| --- | --- |
| `=GROUPBY(A1:A12, E1:E12, SUM, 0, 0, -2)` | North 3090, South 2720, East 1550 (no total, largest first) |
| `=GROUPBY(A1:A12, E1:E12, PERCENTOF, 0, 0)` | East 0.2106, North 0.4198, South 0.3696 |
| `=GROUPBY(B1:B12, C1:C12, LAMBDA(units, MAX(units)), 0, 0)` | Chair 10, Desk 5, Lamp 15 |

Any function that works on a list of values can be the function, such as
`MEDIAN`, `MODE.SNGL` or `ROWS`. A function that needs two arguments, or a
`LAMBDA` with two parameters, also gets the values the share is taken of.

### Several functions

`HSTACK` puts functions side by side, with their names in a row above. `VSTACK`
puts them below each other, with their names in a column:

```formula partial="formula examples" title="Sum and average by region"
=GROUPBY(A1:A12, E1:E12, HSTACK(SUM, AVERAGE))
```

- **Labels:** a second row, or for `VSTACK` a second column, replaces the names:
  `VSTACK(HSTACK(SUM, MAX), {"Total", "Largest"})`. A `LAMBDA` without a label
  shows as `CUSTOM`, several as `CUSTOM1`, `CUSTOM2`.
- **Several value columns:** the first function reads the first column, the
  second function the second, and so on. Other counts are `#VALUE!`.
- **Headers:** with functions side by side, the source's field headers show
  without `field_headers`.
- **Sorting:** a sort order can name each of the function columns side by side,
  and only the first function below each other. In `PIVOTBY`, sorting the
  columns works the other way round.

The list can be the result of any formula, for example
`CHOOSE({1,2}, SUM, MAX)`, a defined name or a `LET` name.

Three things differ from Excel:

- A function name cannot be passed to a `LAMBDA`:
  `=LAMBDA(f, GROUPBY(A1:A12, E1:E12, f))(SUM)` is `#NAME?`.
- With one labelled function below each other and several value columns, as in
  `HSTACK(SUM, "Total")`, Excel puts values beside the wrong groups. Here each
  row holds its own group's value.
- The column subtotals of `PIVOTBY` with one function and several value columns
  hold misplaced values in Excel. Here they hold the subtotals. The total column
  stays empty, as in Excel.

## Your own functions: LAMBDA, MAP, REDUCE, SCAN, BYROW

`LAMBDA` makes a function from parameters and a calculation. The helpers call it
for each value, row, or column.

| Formula | Result |
| --- | --- |
| `=MAP(C1:C3, D1:D3, LAMBDA(units, price, units * price))` | 1000; 800; 480 (spills down) |
| `=REDUCE(0, E1:E12, LAMBDA(total, x, IF(x >= 1000, total + x, total)))` | 2250 |
| `=SCAN(0, E1:E4, LAMBDA(running, x, running + x))` | 1000; 1800; 2280; 2780 (running total) |
| `=BYROW(C1:D3, LAMBDA(row, PRODUCT(row)))` | 1000; 800; 480 |
| `=LET(big, LAMBDA(x, x >= 1000), FILTER(B1:B12, MAP(E1:E12, big)))` | Desk; Desk |

`LET` can name a `LAMBDA` and call it later. Save a reusable `LAMBDA` in
**Formulas › Defined Names › Name Manager** and call it by name, such as
`=MYFN(A1)`. An uncalled `LAMBDA` returns `#CALC!`, and a call
with the wrong number of arguments returns `#VALUE!`. A recursive `LAMBDA` can
call itself about 226 times with one parameter and 255 times with two, fewer
when each call nests deeper expressions, then returns `#NUM!`. Excel allows
5,460 calls with one parameter and 5,459 with two.

## Describe: statistics and ranking

| Formula | Result | Meaning |
| --- | --- | --- |
| `=TRIMMEAN(E1:E12, 0.2)` | 587 | Mean revenue without the top and bottom 10% |
| `=PERCENTILE.EXC(E1:E12, 0.9)` | 1175 | 90th percentile order |
| `=RANK.AVG(E2, E1:E12)` | 3 | The South chair order is the third largest |
| `=SKEW(E1:E12)` | 0.784 | Revenue has a tail of large orders |
| `=FREQUENCY(E1:E12, {500, 1000})` | 6; 5; 1 | Orders up to 500, up to 1,000, and above |
| `=MODE.MULT({4, 10, 6, 4, 15, 10, 8})` | 4; 10 | Every most frequent value |

## Forecast: regression

Monthly revenue for six months was 1200, 1350, 1500, 1580, 1700, and 1850.

| Formula | Result |
| --- | --- |
| `=FORECAST.LINEAR(7, {1200,1350,1500,1580,1700,1850}, {1,2,3,4,5,6})` | 1968 |
| `=TREND({1200;1350;1500;1580;1700;1850}, {1;2;3;4;5;6}, {7;8;9})` | 1968; 2093.14; 2218.29 |
| `=LINEST({1200;1350;1500;1580;1700;1850}, {1;2;3;4;5;6})` | 125.14, 1092 (slope, intercept) |

`LINEST` and `LOGEST` accept more than one predictor column, the `const`
argument, and `stats = TRUE` for five rows of fit statistics. `TREND` and
`GROWTH` project new values from the same fit.

## Forecast: exponential smoothing

Thirteen weeks of orders were 3, 7, 4, 8, 6, 9, 5, 11, 7, 12, 8, 13, and 9,
in B1:B13, with the week numbers 1 to 13 in A1:A13.

| Formula | Result | Meaning |
| --- | --- | --- |
| `=FORECAST.ETS(14, B1:B13, A1:A13)` | 13.80 | Orders expected in week 14 |
| `=FORECAST.ETS.CONFINT(14, B1:B13, A1:A13)` | 1.13 | Half-width of the 95% prediction interval |
| `=FORECAST.ETS.SEASONALITY(B1:B13, A1:A13)` | 2 | Orders alternate in a two-week season |
| `=FORECAST.ETS.STAT(B1:B13, A1:A13, 3)` | 0.25 | Smoothing weight of the seasons |

Excel does not publish how it fits these forecasts. Sheetwrite follows rules
found by testing Excel; the
[Excel function coverage](/docs/reference/excel-function-coverage/) page lists
where its results can differ from Excel's.

## Estimate risk: distributions

| Formula | Result | Meaning |
| --- | --- | --- |
| `=NORM.INV(0.95, 1000, 120)` | 1197.38 | Demand that covers 95% of days, with mean 1000 and deviation 120 |
| `=BINOM.DIST(3, 10, 0.2, FALSE)` | 0.2013 | Chance of exactly 3 returns in 10 orders at a 20% return rate |
| `=CONFIDENCE.T(0.05, STDEV.S(E1:E12), 12)` | 193.05 | Half-width of the 95% interval for mean revenue |

The engine has 36 distribution functions: normal, Student t, chi-squared, F,
binomial, Poisson, exponential, gamma, beta, lognormal, and Weibull, with their
inverses.

## Plan money: finance

| Formula | Result | Meaning |
| --- | --- | --- |
| `=XIRR(H1:H4, I1:I4)` | 0.3897 | Annual return of irregular cash flows (39%) |
| `=XNPV(0.08, H1:H4, I1:I4)` | 1999.96 | Their value today at 8% a year |
| `=PMT(0.06/12, 36, -25000)` | 760.55 | Monthly payment on a 25,000 loan over 3 years at 6% |
| `=CUMIPMT(0.06/12, 36, 25000, 1, 12, 0)` | −1286.73 | Interest paid in the first year of that loan |

The engine also has `MIRR`, `NPER`, `CUMPRINC`, `EFFECT`, `NOMINAL`, and
depreciation functions (`SLN`, `DB`, `DDB`, `SYD`).

## Schedule: working days and dates

| Formula | Result |
| --- | --- |
| `=NETWORKDAYS.INTL(DATE(2026,1,1), DATE(2026,1,31), 1)` | 22 working days |
| `=WORKDAY.INTL(DATE(2026,1,30), 5, "0000011")` | 46059, that is 2026-02-06 |
| `=DATEDIF(DATE(2024,3,15), DATE(2026,1,5), "m")` | 21 full months |
| `=ISOWEEKNUM(DATE(2026,1,5))` | 2 |

The weekend argument is a number or a seven-character mask that starts on
Monday: `"0000011"` means Saturday and Sunday. A holiday range is the optional
last argument.

## Clean text: split, extract, and regex

| Formula | Result |
| --- | --- |
| `=TEXTSPLIT("North,South,East", ",")` | North, South, East (spills across) |
| `=TEXTBEFORE(G1, ";")` | Ref INV-1042 |
| `=TEXTAFTER(G1, "; ")` | ship by Friday |
| `=REGEXEXTRACT(G1, "INV-[0-9]+")` | INV-1042 |
| `=REGEXREPLACE(G4, "[0-9]{3}-[0-9]{4}", "***-****")` | Ref INV-1045; call \*\*\*-\*\*\*\* |
| `=REGEXTEST(G6, "ship by")` | TRUE |
| `=ARRAYTOTEXT({"North", "South"})` | North, South |

Patterns with lookaround, backreferences, or Unicode classes return `#VALUE!`,
never a wrong match. Case-insensitive matching folds ASCII letters only.

A pattern that would take too long also returns `#VALUE!`, as in Excel. All
patterns of one recalculation share a limit of a few seconds. When a filled
column of slow patterns uses it up, the remaining slow ones return `#VALUE!`,
while ordinary patterns still work. Editing one of those cells calculates it
again with a new limit. A simpler pattern is the lasting solution: `[0-9]+`
instead of `([0-9]{1,100}){1,100}`.

## Reshape arrays

| Formula | Result |
| --- | --- |
| `=VSTACK({"Region","Units"}, HSTACK(A1:A3, C1:C3))` | A header row on top of North 4, South 10, North 6 |
| `=TAKE(SORTBY(HSTACK(B1:B12, E1:E12), E1:E12, -1), 3)` | Desk 1250, Desk 1000, Chair 800 |
| `=WRAPROWS(SEQUENCE(6), 3)` | 1, 2, 3 / 4, 5, 6 |
| `=TOCOL({1,2;3,4})` | 1; 2; 3; 4 |
| `=EXPAND({1,2;3,4}, 3, 3, 0)` | The 2 × 2 array padded to 3 × 3 with 0 |

`SORTBY` keeps equal items in their order. `TOCOL` and `TOROW` can skip blanks
and errors and read by row or by column.

## Query tables: database functions

Database functions take a table with a header row, a field, and a criteria table
with the same headers. Criteria columns use AND, and criteria rows use OR.

The example sheet has no header row, so these examples use a small table of the
first three orders in `K1:L4` (`Region`, `Units` above North 4, South 10, North 6)
and the criteria `Region` above `North` in `N1:N2`.

| Formula | Result |
| --- | --- |
| `=DSUM(K1:L4, "Units", N1:N2)` | 10 |
| `=DAVERAGE(K1:L4, "Units", N1:N2)` | 5 |

The table must be a reference, as in Excel: a formula that gives it an array
constant, an operator such as `K1:L4+0`, or a function such as `VSTACK` or
`SEQUENCE` is refused when it is entered.

## Matrices

| Formula | Result |
| --- | --- |
| `=MMULT({1,2;3,4}, {5;6})` | 17; 39 |
| `=MINVERSE({4,7;2,6})` | 0.6, −0.7 / −0.2, 0.4 |
| `=MDETERM({4,7;2,6})` | 10 |
| `=SUMSQ(C1:C3)` | 152 |

`MMULT`, `MINVERSE` and `MDETERM` work on matrices up to 1,024 × 1,024, the
largest square one array holds. A larger matrix returns `#NUM!`, where Excel
still computes it (Excel was checked up to 3,000 × 3,000).

## Aggregates that skip rows

`AGGREGATE` applies one of 19 functions and can skip values as its options
say. As in Excel, options 1, 3, 5, and 7 skip hidden rows: the rows that a
filter hides, the rows that you hide, and the rows of a collapsed row group.
Options 2, 3, 6, and 7 skip error values, and options 0 to 3 skip cells whose
formula calls `SUBTOTAL` or `AGGREGATE`. Hidden columns do not change the
result.

| Formula | Result |
| --- | --- |
| `=AGGREGATE(9, 5, B2:B100)` | The sum of the rows of `B2:B100` that are not hidden |
| `=AGGREGATE(4, 6, B2:B100)` | The largest value of `B2:B100`, without its error values |

## Limits

- All these functions use the normal spill, shape, memory, and work limits. A
  result that does not fit returns an error, not a partial result.
- Each function's exact argument rules are in the
  [function reference](/docs/reference/formula-functions/).

## Function families

The engine, `@sheetwrite/wasm`, loads these functions by [engine family](/docs/start/engine-families/), the first time a formula calls one; the formula shows `#GETTING_DATA` until its family arrives.

| Functions | Examples | Engine family |
| --- | --- | --- |
| Distributions | `NORM.DIST`, `T.INV.2T`, `CHISQ.DIST.RT`, `BINOM.DIST`, `GAMMA.INV`, `CONFIDENCE.T` | `stats` |
| Excel 2007 compatibility | `STDEV`, `VAR`, `NORMDIST`, `TDIST`, `CHITEST`, `TTEST` | `stats` |
| Descriptive statistics | `TRIMMEAN`, `PERCENTILE.EXC`, `RANK.AVG`, `SKEW`, `KURT`, `FORECAST.LINEAR` | `stats` |
| Exponential smoothing | `FORECAST.ETS`, `FORECAST.ETS.CONFINT`, `FORECAST.ETS.SEASONALITY`, `FORECAST.ETS.STAT` | `forecast` |
| Regression | `LINEST`, `LOGEST`, `TREND`, `GROWTH`, `FREQUENCY`, `MODE.MULT` | `stats` |
| Finance | `XIRR`, `XNPV`, `MIRR`, `NPER`, `CUMIPMT`, `DDB` | `finance` |
| Securities | `PRICE`, `YIELD`, `ACCRINT`, `COUPNCD`, `DURATION`, `TBILLPRICE` | `finance` |
| Dates | `NETWORKDAYS.INTL`, `WORKDAY.INTL`, `DATEDIF`, `ISOWEEKNUM` | `dates` |
| Text and regex | `TEXTSPLIT`, `TEXTBEFORE`, `TEXTAFTER`, `REGEXEXTRACT`, `REGEXREPLACE`, `ARRAYTOTEXT` | `text` |
| Database | `DSUM`, `DAVERAGE`, `DCOUNT`, `DGET`, `DMAX`, `DSTDEV` | `database` |
| Math and matrices | `AGGREGATE`, `MMULT`, `MINVERSE`, `MDETERM`, `SUMSQ`, `COMBIN` | `math` |
| Unit conversion | `CONVERT` | `engineering` |
| Bessel functions | `BESSELJ`, `BESSELY`, `BESSELI`, `BESSELK` | `engineering` |
| Complex numbers | `COMPLEX`, `IMSUM`, `IMPRODUCT`, `IMABS`, `IMEXP`, `IMSQRT` | `engineering` |
| Engineering | `DEC2HEX`, `HEX2DEC`, `BITAND`, `BITLSHIFT`, `ERF`, `GESTEP` | `engineering` |
| Pivot data | `GETPIVOTDATA` | `pivot` |
| Reshaping | `SORTBY`, `HSTACK`, `VSTACK`, `TOCOL`, `WRAPROWS`, `EXPAND` | `array` |
| LAMBDA | `LAMBDA`, `MAP`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, `MAKEARRAY`, `ISOMITTED` | `lambda` |
| Grouping | `GROUPBY`, `PIVOTBY`, `PERCENTOF` | `array` |

The [formula analysis showcase](/showcases/formulas/) runs thirteen panels of them live over 20,000 orders, and the [analysis formulas guide](/docs/features/formulas/analysis-formulas/) shows each family with examples.

Limits of these functions:

- `LAMBDA` parameters bind lexically, and `LET` can bind a `LAMBDA`. An uncalled `LAMBDA` returns `#CALC!`. A call with the wrong number of arguments returns `#VALUE!`. Calls nested inside one another count the levels of every body they evaluate, up to 2,048 levels in all: a one-parameter recursion goes about 226 calls deep. One outer helper or call makes at most 2,000,000 `LAMBDA` calls. Past either limit, or where the engine's stack would run out first, the call returns `#NUM!`.
- `GROUPBY` and `PIVOTBY` accept one built-in function name, such as `SUM`, or a `LAMBDA` with one or two parameters. A vector of functions, such as `HSTACK(SUM,AVERAGE)`, returns `#VALUE!`.
- `GROUPBY` and `PIVOTBY` read every source row of a full worksheet. The source rows do not count against the 2,000,000-operation limit; the groups, the sorting, the result cells and the rows passed to each `LAMBDA` or other function do. Each source value also counts once for every group, subtotal and total it belongs to, up to 16,777,216 in all (with two row fields, one column field and one value column, a source row counts 11). Past either limit, or past the 1,000,000-cell result limit, they return `#NUM!`.
- Regex functions do not support lookaround, backreferences, or Unicode classes. Such patterns return `#VALUE!`, never a wrong match.

