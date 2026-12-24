---
title: Authoring and references
description: How Sheetwrite stores formulas, how references and names work, how values convert between types, and which errors a formula can show.
order: 10
icon: cell-reference
---

```ts prelude="core" partial="requires an initialized grid with the inputs shown below" title="Add a range"
grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 1 },
      value: { kind: "formula", src: "=SUM(A1:A3)" } },
  ],
});
```

<div class="sw-grid-result" data-caption="Result: inputs in A1:A3, sum in B1">

| 2 | **12** |
| --- | --- |
| 4 | |
| 6 | |

</div>

[Try it live — formula showcase](/showcases/formulas/). Edit a formula to try this example.

<details>
<summary>Full setup</summary>

```ts compile title="Add a range in a grid"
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
        { key: "a", header: "A", width: 120 },
        { key: "result", header: "Result", width: 120 },
      ],
    }],
  },
  data: { rowCount: 3, columns: { a: [2, 4, 6], result: [null, null, null] } },
});

grid.applyTransaction({
  patches: [
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 1 },
      value: { kind: "formula", src: "=SUM(A1:A3)" } },
  ],
});
```

</details>

Sheetwrite evaluates formulas in the Rust/WASM calculation engine. Formula sources are persisted exactly as document values; evaluated results are cached for rendering, queries, export, and dependent formulas.

Sheetwrite intentionally implements a coherent spreadsheet subset. It does **not** claim full Google Sheets or Excel formula parity.

See the [function reference](/docs/reference/formula-functions/) for the complete list of functions and the [detailed compatibility results](/docs/reference/compatibility-results/) for checked operator, spill, preservation, and unsupported boundaries.

## Authoring formulas

A formula is a `CellValue` with `kind: "formula"`. The leading `=` is optional at the storage API, although UI input conventionally includes it.

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
grid.applyTransaction({
  patches: [
    {
      op: "set",
      addr: { sheet: "sheet1", row: 5, col: 4 },
      value: { kind: "formula", src: "=SUM(E1:E5)" },
    },
  ],
});
```

`store.getFormula(address)` returns the source. `store.getCell(address).resolved` returns the calculated value or error. A function Sheetwrite does not have shows `#NAME?`, but the formula is kept: you can still read it, and it is saved in snapshots and XLSX files, so a later version can calculate it.

## Supported formulas

The [function reference](/docs/reference/formula-functions/) lists every function Sheetwrite calculates, grouped by category, with its aliases, syntax and known differences from Excel, and each function has its own page with the checks recorded in Excel. It is generated from the list the engine itself is tested against. A function that exists in Excel, Google Sheets or OpenFormula is supported only if it is listed there.

[Browse the function reference →](/docs/reference/formula-functions/)

Function names are case-insensitive. Commas are the only documented argument separator. Interior omitted optional arguments are preserved (`XLOOKUP(key, keys, results,, 0)`). Locale-specific separators are not accepted.

As in Excel, an argument left empty is not the same as one left out. It is an empty value, which reads as 0, empty text or `FALSE`: `=ROUND(2.567,)` is 3 and `=AVERAGE(5,)` is 2.5. Some options, such as those of `XLOOKUP` and `CEILING.MATH`, use their default when they are empty.

## Values, type conversion and errors

Persisted literals and evaluated formula results use `string | number | boolean | null`. Boolean literals entered as `TRUE`/`FALSE`, formula comparisons, XLSX boolean cells, snapshots, visible windows, clipboard output, and CSV/TSV output remain booleans end to end. Display and text export use uppercase `TRUE` and `FALSE`.

| Sentinel | Meaning |
| --- | --- |
| `#REF!` | Missing sheet/cell reference or invalid reference structure. |
| `#VALUE!` | Wrong value type, malformed formula, invalid arity, or range-shape mismatch. |
| `#DIV/0!` | Division/modulo by zero or an empty criteria average. |
| `#NAME?` | Unknown function or unresolved named range. |
| `#N/A` | Lookup did not find a compatible value. |
| `#NULL!` | An intersection (the space operator) of ranges that do not overlap, such as `=SUM(A1:A2 C1:C2)`. |
| `#NUM!` | Non-finite numeric result, excessive recursion, or an oversized range. |
| `#SPILL!` | A dynamic result intersects content, another spill, a merge, validation/protection metadata, or a sheet boundary. |
| `#CALC!` | A supported array calculation has no result, such as `FILTER` without matches or an empty fallback. |
| `#GETTING_DATA` | A formula depends on datasource cells that have not loaded yet, or calls a function whose [engine family](/docs/start/engine-families/) has not loaded yet. The cell shows a faint, static loading bar; `getCell` returns `#GETTING_DATA`. Excel has no such error; an XLSX export leaves the value for Excel to calculate. |

Errors are values for display and dependency propagation, not `NaN` or blank rendering. `IFERROR` can replace them. A circular reference is not an error: as in Excel, it shows 0 while [iterative calculation](/docs/features/formulas/iterative-calculation/#while-iteration-is-off) is off. Unsupported or malformed source remains stored even when the result is an error.

Coercion follows these documented rules:

- Arithmetic converts numeric text and booleans (`TRUE = 1`, `FALSE = 0`); nonnumeric text returns `#VALUE!`. Numeric text is what `VALUE` reads, as Excel (English, United States) reads it. The rule is the same in every country, so `="1,5"+1` is `#VALUE!`; [Text in calculations](/docs/features/formatting/number-formats/#text-in-calculations) says why and what to use instead:
  - a number with `,` group separators, a sign, `$` or `€`, parentheses for a negative, or `%` (`1,234.5%`, `-$5`, `($1,234.50)`, `5 €`);
  - a whole number and a fraction (`1 1/2`);
  - a date in digits or with a month name (`2024-01-31`, `1/31/2024`, `1/31/24`, `Jan 15, 2024`, `15-Jan-2024`, `Sept-2024`); a month and a day without a year (`1/31`, `Jan 15`) fall in the current year;
  - a time (`13:30`, `1:30:15 PM`, `1 PM`), alone, after a date and a space, or before one.

  A date with a time reads as the date's serial plus the fraction of a day, so `="2024-01-31 12:00"+0` is 45322.5. The text must be one of these as a whole: only space characters may surround it, so `2024-01-31 notes`, `1 234`, `2024-01-31T06:00` and a number followed by a no-break space stay text. Digits of other scripts, such as Arabic-Indic `١٢٣`, read as 0–9. A number of `1E308` or more is text. Date arguments read the same text, and `NUMBERVALUE` takes its own separators and ignores spaces.
- A boolean or text typed directly as an argument may be converted by numeric functions. Text and booleans inside a range are ignored by functions such as `SUM`, as in other spreadsheets.
- An empty single value counts as zero in arithmetic. Empty cells in a range are skipped.
- Comparisons are case-insensitive for text and use spreadsheet type ordering.
- A number that becomes text, as in `=(0.1+0.2)&""`, keeps 15 significant digits, as in Excel: the result is `0.3`. Exponents from -9 to 14 give plain digits, and other numbers use scientific notation, such as `1E+15`.
- When a formula ends in `+` or `-` and almost nothing is left of the number on the left, the result is 0, as in Excel: `=0.5-0.4-0.1` is 0 and not -2.78E-17. "Almost nothing" means that the result's power of two is at least 50 lower.
- Only the last operator does this. With parentheses around the formula, inside a function or in a comparison, the rest stays: `=(0.5-0.4-0.1)` is -2.78E-17, and `=0.5-0.4-0.1=0` is `FALSE`. The body of a `LAMBDA` counts as a formula of its own.
- `SUM`, `AVERAGE`, `AVERAGEA`, `SUBTOTAL` and `AGGREGATE` do the same with the last number they add. `SUMIF`, `SUMPRODUCT` and `DSUM` don't.
- `INT`, `TRUNC` and the rounding functions read their number at 15 significant digits, so `=INT(100*1.15)` is 115. `MOD` and `QUOTIENT` calculate with every digit.
- `AND`, `OR`, `NOT`, and `IF` accept booleans, numbers, and the text `TRUE`/`FALSE`.

## LET bindings

`LET(name1, value1, [name2, value2, …], calculation)` supports lexical, case-insensitive local names. A name starts with an ASCII letter or `_`; subsequent characters may also contain ASCII digits or `.`. Inner `LET` bindings shadow outer bindings, and each value expression can see only earlier bindings.

Bindings are lazy. Only names reachable from `calculation` are expanded and evaluated, so an unused cell read, error, or `NOW()` does not become a dependency, error, or volatile marker. A used binding preserves ordinary formula dependency, spill, copy/fill, and structural-reference behavior. `LET(x,1/0,7)` therefore returns `7`, while `LET(x,A1,x+1)` tracks `A1`.

One `LET` admits at most 126 bindings. Expansion admits at most 16,384 AST nodes across reachable bindings. Invalid name/arity/binding structure returns `#VALUE!`; expansion beyond the node ceiling returns `#NUM!`. A `LET` value can be a `LAMBDA`; see [Function families](/docs/features/formulas/analysis-formulas/#function-families).

## References, ranges, and named ranges

A1 cells (`A1`, `$B12`, `AA$3`), rectangular ranges (`A1:B3`), whole columns and rows (`A:C`, `$2:$5`), and cross-sheet references (`Sales!E2`, `'Sales 2026'!E2:E10`, `Sales!E:E`) are supported. A reference must be inside column `XFD` and row 1048576; a token past them, such as `XYZ1`, is a name. A cell past the sheet's last row or column is empty, as in Excel: `=A20` is 0 on a sheet of 8 rows, and the formula follows once the sheet grows and the cell gets a value. A whole column or row reads only the cells that the sheet has, and a row or column edit keeps it whole. Numbers can have an exponent, such as `1E3` or `1.5E-3`. Absolute markers affect fill/structural rewriting; they do not change evaluation.

References to other workbooks use Excel's forms: `[Budget.xlsx]Annual!C10`, `[Budget.xlsx]Annual!C10:C25`, `'[Budget 2024.xlsx]Annual Plan'!C10` and `'C:\Reports\[Budget.xlsx]Annual'!C10`. The formula text stays as written, a fill moves relative references, and row, column and sheet edits in this workbook do not change them. Sheetwrite never opens the other workbook. A reference shows the value saved for its link, as Excel does when it opens a file with links, and `#REF!` when nothing was saved for that sheet. A cell without a saved value counts as empty, also in a formula you type now. The other workbook may have a value there: update the link to see it.

The saved values are `workbook.externalLinks` in a snapshot: for each linked workbook, its file name (`book`), where it is (`target`), and the saved cells of each sheet. `validateWorkbookSnapshot` checks only the shape of the links; the store checks each saved cell when it loads, and fails the load with `invalid-snapshot` for a cell outside the sheet limits or a value that formulas cannot hold. XLSX import reads them from Excel's external link parts, and formulas that read a link stay live. XLSX export writes an unchanged link part back byte for byte, writes a changed link from its saved values, and adds a link without values for a workbook that a formula names but the workbook has no link for. A link also keeps the defined names of the linked workbook (`names`: each `name`, the cell or range it `refersTo`, and its `sheet` for a name of one sheet). Formulas use them as Excel shows them: `Budget.xlsx!Total`, `'C:\Reports\Budget.xlsx'!Total`, or `[Budget.xlsx]Annual!Total` for a name of one sheet. A name shows the saved values of the cells it refers to, and `#REF!` when the link does not hold it. XLSX import reads the names from the link part and turns `[1]!Total` into `Budget.xlsx!Total`; export writes them back.

The link commands load from `@sheetwrite/core/external-links`. `updateExternalLinks(grid, resolve)` asks your resolver for the current values of each linked workbook, as Excel's **Update Values** does. The resolver receives the book name, its target and the sheet names. It returns the sheets with their cells, or `null` when the workbook is not available:

```ts prelude="core" partial="requires a mounted grid" title="Partial example"
import { updateExternalLinks } from "@sheetwrite/core/external-links";

const updates = await updateExternalLinks(grid, async ({ target }) => {
  const response = await fetch(`/api/workbook-values?target=${encodeURIComponent(target)}`);
  return response.ok ? await response.json() : null;
});
```

`changeExternalLinkSource(grid, book, { book, target })` points the formulas at another workbook, as **Change Source** does. `breakExternalLinks(grid, books)` replaces them with their values and removes the links, as **Break Link** does. Each command is one undoable change, which syncs to collaborators. Excel clears Undo after **Update Values** and **Break Link**; Sheetwrite keeps them undoable, and an undo restores the links and the formulas.

In the grid, **Data › Queries & Connections › Edit Links** lists each link with its location and status, and offers **Update Values**, **Change Source** and **Break Link**. The command shows only for a workbook with links, and the panel loads on first use. **Update Values** needs a resolver: install `externalLinksAddon({ resolve })` from `@sheetwrite/core/external-links` through `initSheetwrite`, or give one grid its own with `createGrid(host, { addons: { externalLinks: { resolve } } })`. Without it, the panel offers **Change Source** and **Break Link** only.

Named ranges are document operations and snapshot metadata:

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
grid.applyTransaction({
  patches: [
    {
      op: "setNamedRange",
      namedRange: {
        name: "Revenue",
        range: {
          sheet: "data",
          start: { row: 1, col: 4 },
          end: { row: 100, col: 4 },
        },
      },
    },
    {
      op: "setNamedRange",
      namedRange: {
        name: "Revenue",
        scope: "summary",
        range: {
          sheet: "data",
          start: { row: 1, col: 5 },
          end: { row: 100, col: 5 },
        },
      },
    },
  ],
});
```

A formula on `summary` resolves the sheet-scoped `Revenue`; formulas on other sheets resolve the workbook definition. Names are case-insensitive and follow [Excel's rule](https://support.microsoft.com/office/4d0f13ac-53b7-422e-afd2-abd7ff379c64): a name starts with a letter, `_` or `\`, goes on with letters, digits, `_`, `.` and `\`, has at most 255 characters, and is not `TRUE`, `FALSE` or a cell reference. Only references within Excel's sheet count, so `Sales2026` and `XFE1` are names (columns end at `XFD`), while `XFD1`, `R1C1`, `R` and `C` are not. Documents, operations, the name box and Name Manager accept only such names. Row/column insertions, removals, and moves rebase their rectangles. Deleting the complete target or its scope removes the definition; formulas then fall back to a workbook definition or evaluate to `#NAME?`.

A formula on any sheet reads another sheet's name through that sheet, as in Excel: `=Summary!Revenue` (or `='5 Day Roll'!RollLiquids` for a name that needs quotes) reads the name scoped to that sheet, and the workbook definition when the sheet has none of its own. A name the sheet does not have reads `#NAME?`. The formula follows a rename of the sheet and reads `#REF!` once the sheet is deleted. The shell's name box takes the same form, such as `summary!Revenue`.

### Defined-name formulas and Name Manager

Open **Formulas › Defined Names › Name Manager** to list, add, edit, or delete
workbook and sheet-scoped names. The list is sorted by name, as Excel's is; the
workbook's definition of a name comes before a sheet's. **Define Name** starts
with the selected range.
The full ribbon, compact ribbon, and toolbar share these commands. The panel
loads on first use. Each save or delete is one undo step and uses the same
document operations as collaboration.

The shell's name box works with names as Excel's does. Type a defined name and
press Enter to select the range it refers to, on its sheet: a name scoped to the
active sheet comes before a workbook name, and a table name selects the table's
data rows. While the selection is exactly the range a defined name refers to,
the name box shows that name in place of the cell's address. When several
names refer to that range, it shows the first from A to Z, as Excel does,
whether each is a workbook name or scoped to the active sheet.
Type a new name to define it as a workbook name for the selection,
as one undo step that Name Manager lists. Type a union of references, such as
`A1:A12,E1:E12,G1:G12`, to select each range as one multi-range selection; the
first range's top-left cell is the active cell, and a part can also be the name
of a range on the active sheet. R1C1 references work too, as in Excel: `R2C3`
goes to C2, `R[1]C` to the cell below, and `R` or `C` alone selects the active
cell's row or column. A reference past the sheet's last row adds the rows it
needs, as one undo step, since Excel's sheet always has 1,048,576 rows; a data
grid keeps its rows. Text that is neither a reference nor a valid name, or a
name that holds no single range (such as `Rate` below), shows Excel's
"Reference isn't valid." in an alert. After Enter the grid has the keys, also
when you place the name box yourself without a `focusGrid` callback.

A definition holds either `range` or `formula`, never both. Plain named formulas
cover constants, calculated values, ranges, relative references,
and sheet-scoped names. Relative references are based on A1: a name defined as
`=A1*2`, used in C5, reads C5. Use `$` markers for fixed references.

```ts prelude="core" partial="requires an initialized grid" title="Define reusable formulas"
grid.applyTransaction({
  patches: [
    { op: "setNamedRange", namedRange: { name: "Rate", formula: "=0.2" } },
    { op: "setNamedRange", namedRange: { name: "MYFN", formula: "=LAMBDA(value,value+1)" } },
    { op: "set", addr: { sheet: "sheet1", row: 0, col: 1 },
      value: { kind: "formula", src: "=MYFN(A1)" } },
  ],
});
```

A parameter in brackets is optional: `=LAMBDA(a,[b],IF(ISOMITTED(b),a,a+b))(1)`
is 1.

Named `LAMBDA` calls load the engine's `lambda` family, and show `#GETTING_DATA`
until it arrives.
Recursive named functions return `#NUM!` past 255 nested calls when the call
stands alone, past 226 when something is added to its result, as in `1+F(n-1)`,
and sooner when each call nests deeper expressions.
Excel allows 5,460 calls with one parameter and 5,459 with two.

XLSX keeps formula names in native `definedName` elements. Cells and names use
the same engine conversion rule: import removes Excel's future-function,
parameter and eta prefixes; export writes `_xlfn.` for future functions,
`_xlfn._xlws.` for `FILTER` and `SORT`, `_xlpm.` for `LET` bindings and `LAMBDA`
parameters, `_xlop.` where a `LAMBDA` declares an optional parameter, and `_xleta.` for a function passed by its name, such as `SUM` in
`=GROUPBY(A2:A9,B2:B9,SUM)`, which Excel otherwise reads as an undefined name.
The converter also maps `A1#` to `_xlfn.ANCHORARRAY(A1)`. Text literals, sheet
names, and table column names are not changed.

Each workbook converts its distinct cell and name formulas in one engine call.
A workbook without formulas, including one with only range names, does not load
a formula engine. Conversion reuses the initialized document engine or releases
a temporary engine when conversion finishes.


## Date/time semantics

Dates are numbers: whole days since the spreadsheet epoch, with a fractional day for time. Sheetwrite uses only the Excel 1900 date system on this path:

- serial `0` maps to `1899-12-31`
- `DATE(1900,1,1) = 1`
- serial `60` is retained as the compatibility-only, non-Gregorian date `1900-02-29`
- `DATE(1900,3,1) = 61`
- `DATE` treats 1900 as a leap year for this serial boundary and normalizes month/day overflow; `DATE(2024,13,1)` is 2025-01-01
- `DATEVALUE` and `TIMEVALUE` read the dates and times that [numeric text](#values-type-conversion-and-errors) reads, as Excel (English, United States) does, and never consult the host locale. `DATEVALUE` gives the date's whole day: `DATEVALUE("1/31/2024 13:30")` is 45322, and a time alone is 0. `TIMEVALUE` gives the part after the day: `TIMEVALUE("1/31/2024 13:30")` is 0.5625, and a date alone is 0. A number, an amount or a fraction is `#VALUE!` for both, so `DATEVALUE("45000")` is `#VALUE!`.

`TEXT` takes the same format codes as cell number formats, such as `yyyy-mm-dd` or `hh:mm:ss`; see [Number formats](/docs/features/formatting/number-formats/).

Text evaluation is host-locale neutral. Function argument separators stay commas; `VALUE` uses `.` decimal and `,` grouping, and `NUMBERVALUE(text, [decimal_separator], [group_separator])` uses those same defaults unless the separators are supplied explicitly. Case conversion uses Unicode mappings, not browser locale. `LEN`, `LEFT`, `RIGHT`, and `MID` count Unicode scalar values rather than UTF-16 code units. Text results follow Excel's limit of 32,767 UTF-16 units, where an emoji counts two: `REPT`, `SUBSTITUTE` and `REPLACE` return `#VALUE!` past it, `CONCAT`, `TEXTJOIN`, `VALUETOTEXT` and `ARRAYTOTEXT` return `#CALC!`, and `&` and `CONCATENATE` cut the text there. Text longer than 255 UTF-16 units is `#VALUE!` as a criterion of `COUNTIF`, `SUMIF` and the other `*IF` and `*IFS` functions, as the lookup value of `MATCH`, `LOOKUP`, `VLOOKUP` and `HLOOKUP`, and as the text `SEARCH` looks for; `FIND`, `XLOOKUP` and `XMATCH` take it.

## Cell information functions

- `FORMULATEXT(reference)` returns the formula source of the top-left cell of `reference`. It returns `#N/A` when that cell holds no formula, and `#VALUE!` when the argument is not a reference.
- `ISFORMULA(reference)` returns `TRUE` when the top-left cell of `reference` holds a formula, and `FALSE` otherwise.
- `HYPERLINK(link, [friendly_name])` returns `friendly_name`, or `link` when there is no friendly name. The grid does not open the link; use [`Grid.setHyperlink`](/docs/api/core/grid/#grid-set-hyperlink) for links that open.
- `CELL(info_type, [reference])` supports the info types `address`, `col`, `contents`, `row` and `type`. Other info types, such as `format` or `width`, return `#VALUE!`, because number formats and column widths live in the host. Without `reference`, `CELL` describes the cell of the formula, as in LibreOffice.

Cells inside a spilled range hold no formula. As in Excel, `FORMULATEXT`, `ISFORMULA` and `CELL` with `address`, `row` or `col` can read the formula's own cell. Given a range, `FORMULATEXT` and `ISFORMULA` return one result for each cell and spill, and given a union they read its first area. `CELL("contents")` or `CELL("type")` of its own cell reads its value, a circular reference, and shows 0, as in Excel.

## Unsupported categories

A formula reads no data over the network: the only download it can start is the engine's own [function family](/docs/start/engine-families/), from the page's assets, the first time it needs one. Formula evaluation runs no JavaScript from the document, only the functions that the host installs with [`functionsAddon`](/docs/features/formulas/custom-functions/). Network functions, external/live-data providers and cube/OLAP functions are unsupported. Examples include `WEBSERVICE`, `GOOGLEFINANCE`, `IMPORT*`, `RTD`, and `CUBEVALUE`. A reference to another workbook shows the values saved for its link, as described above; it never opens that workbook.

Unsupported names evaluate to `#NAME?` while preserving source for snapshots and interchange. There is no compatibility shim or side-effecting fallback. [Unsupported functions](/docs/reference/formula-functions/#unsupported-functions) lists each group, why it is unsupported, and what its cells show.

## Performance evidence

The [engine guide](/docs/performance/formula-engine/) shows function coverage, download size, and analysis workloads. Small timing differences do not show that one function is faster. Follow the [performance evidence guide](/docs/performance/) to capture and check measurements; resource ceilings are not benchmark results.

## Point mode and reference rewriting

While editing a formula, clicking a cell inserts its A1 reference and dragging inserts a range. Relative references shift during fill; `$`-absolute axes remain fixed. Structural row/column edits rewrite direct and named references while preserving stable sheet identity.

The same `$`-aware utility is public:

```ts prelude="core" partial="requires surrounding host state" title="Partial example"
import { shiftA1Refs } from "@sheetwrite/core";

shiftA1Refs("A1 + $B$1", 0, 1); // "B1 + $B$1"
```

A1 address helpers are exported as `cellA1`, `colToA1`, `labelToCol`, and `rangeA1`.

