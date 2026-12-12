# @sheetwrite/wasm

## 0.8.0

### Minor Changes

- [#1763](https://github.com/chh-ay/sheetwrite/pull/1763) [`73ff2b4`](https://github.com/chh-ay/sheetwrite/commit/73ff2b436977eb9facb73572b138eef8e4e00419) Thanks [@chh-ay](https://github.com/chh-ay)! - Data model: calculated columns, as Power Pivot's. A calculated column adds a DAX formula column to a model table, computed per row; measures read it and model pivots group by it. The store's `getCalculatedColumns`, `setCalculatedColumn` and `removeCalculatedColumn` and the Calculated Columns panel, in the menu of Data › Measures, edit them, each change one undo step, and PivotTable Fields lists them. The field list no longer squeezes a pivot's own fields to nothing when related tables or measures fill its pane, and on a phone the first Field List press opens it. XLSX export writes them into Excel's data model with their values, Excel calculates the same values, and import reads them back from Excel's files.

- [#1755](https://github.com/chh-ay/sheetwrite/pull/1755) [`8bca268`](https://github.com/chh-ay/sheetwrite/commit/8bca26839151c22748e5e42995d09f003d141b63) Thanks [@chh-ay](https://github.com/chh-ay)! - Tables can be marked as date tables, as with Excel's Mark as Date Table: in the data model panel, pick a table's date column, or call `store.setDateTable({ table, column })` and `store.removeDateTable(table)`. A filter on a date table's date column, such as the dates `TOTALYTD` computes, replaces every other filter on that table, so a month on the rows no longer cuts a year to date down to that month. As in Excel, a table related to the facts by a column of dates acts as a date table without a mark, and a table related by another key, such as a whole-number `DateKey`, acts as one only when marked. The mark is undoable, synced and kept in version history. XLSX export writes it into Excel's data model, where Excel opens the table marked, and import reads Excel's marks.

- [#1714](https://github.com/chh-ay/sheetwrite/pull/1714) [`31522c1`](https://github.com/chh-ay/sheetwrite/commit/31522c155f12cfee0b7babe8da0f2e93f5fb189f) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures of the data model are DAX, the formula language of Excel's Power Pivot, so a measure from Excel works in Sheetwrite and its formula text is what Excel's data model holds. A measure can use `VAR`/`RETURN`, `'Table Name'[Column]`, the iterators `SUMX`, `AVERAGEX`, `MINX`, `MAXX` and `COUNTX`, `FILTER`, `ALL` and `ALLEXCEPT` over tables, `VALUES`, `DISTINCT`, `DISTINCTCOUNT`, `COUNTROWS`, `RELATED`, `DIVIDE` and `IN`, and `CALCULATE` with any filter on one column or a table expression, with DAX's row context and context transition. Values follow DAX, so an aggregate of no rows is BLANK and `BLANK()+1` is 1. Every function's results were checked against Excel's own data model.
  
  Measures written in 0.7's cell formula subset are DAX already and keep working. Array arithmetic over columns is not DAX: write `=SUMPRODUCT(T[a],T[b])` as `=SUMX(T, T[a]*T[b])`. `getMeasureStatus` reports `syntax` for a formula that is not DAX or calls a function DAX does not have, and renaming a table, column or measure rewrites DAX references. The engine exports `checkDaxSyntax` and `renameDaxReference`.

- [#1756](https://github.com/chh-ay/sheetwrite/pull/1756) [`fd067e7`](https://github.com/chh-ay/sheetwrite/commit/fd067e7e888670b3a9fdf522b87a7ba9dc78db9b) Thanks [@chh-ay](https://github.com/chh-ay)! - A model pivot whose values are measures lists the items Excel's PivotTable over its data model lists: every item of a field's table, including the "(blank)" item of keys that match no row, and every combination of the items of different tables, minus the items where every measure is BLANK. So a region whose customers have no orders shows when a measure such as `=COUNTROWS(Customers)` has a value there, and a region where every measure is BLANK is left out. The rows were checked against Excel's own pivot tables.

- [#1755](https://github.com/chh-ay/sheetwrite/pull/1755) [`8bca268`](https://github.com/chh-ay/sheetwrite/commit/8bca26839151c22748e5e42995d09f003d141b63) Thanks [@chh-ay](https://github.com/chh-ay)! - Measures can use DAX time intelligence over a table of dates: `TOTALYTD`, `TOTALQTD` and `TOTALMTD` (with a fiscal year end such as `"6/30"`), `DATESYTD`, `DATESQTD`, `DATESMTD`, `SAMEPERIODLASTYEAR`, `DATEADD`, and the `PREVIOUS` and `NEXT` month, quarter and year functions, so `=CALCULATE([Sales], SAMEPERIODLASTYEAR(Dates[Date]))` is last year's sales. Values by month, year and in total were checked against Excel's own data model, and XLSX export writes these measures into Excel's model, where Excel computes the same values.

- [#1749](https://github.com/chh-ay/sheetwrite/pull/1749) [`a0d83c1`](https://github.com/chh-ay/sheetwrite/commit/a0d83c11118e5aa0785e2e9bc6650a7363f4d712) Thanks [@chh-ay](https://github.com/chh-ay)! - Relationships of the data model can be inactive, as in Excel: `active: false` on a relationship, or the Active box in the Relationships panel. Two tables may then relate through several key pairs, with one active path between them. A measure turns an inactive relationship on with `USERELATIONSHIP` as a `CALCULATE` filter argument, so `=CALCULATE(SUM(Orders[Qty]), USERELATIONSHIP(Orders[ShipDay], Days[Day]))` is the quantity shipped on each day. Pivots group only through active relationships, and the values were checked against Excel's own data model.
  
  XLSX export writes an inactive relationship into Excel's data model as Excel does, so Excel lists it as inactive and computes `USERELATIONSHIP` measures with the same values, and import reads the inactive relationships of an Excel data model.

- [#1524](https://github.com/chh-ay/sheetwrite/pull/1524) [`91eed47`](https://github.com/chh-ay/sheetwrite/commit/91eed47755a5ba1cef6778a5ff9f2834f59c6af5) Thanks [@chh-ay](https://github.com/chh-ay)! - Every function, LAMBDA, GROUPBY and PIVOTBY, pivot table and data model computes with `@sheetwrite/wasm`, and `@sheetwrite/formulas` is no longer published. The engine downloads a primary module about the size of the 0.7 default engine, and loads 13 engine families on demand: `stats`, `finance`, `engineering`, `math`, `array`, `lambda`, `text`, `dates`, `database`, `pivot`, `xlsx`, `memory` and `functions`. A formula that calls a function of a family that has not loaded shows `#LOADING!`, and recalculates when the family arrives. Node loads every family with the engine. `initSheetwrite({ engine: { preload } })` loads families up front (`"all"` or a list), `loadEngineFamilies(names)` loads them later, and an add-on lists the families it needs in `engineFamilies`. Core exports the `EngineFamily` and `EngineOptions` types; `@sheetwrite/wasm` exports `FAMILY_NAMES`, `FAMILY_BITS`, `families` and `EngineFamily`, and ships each family as `pkg/families/<name>.wasm`, which bundlers copy through `new URL(..., import.meta.url)`.
  
  Migration: remove `@sheetwrite/formulas` from your dependencies and `engine: formulas` from `initSheetwrite()`; the `SheetwriteEngine` type is removed. To keep every function resident from the start, as the full engine was, call `initSheetwrite({ engine: { preload: "all" } })`. `grid.getRuntimeResourceSnapshot()` and `SheetwriteStore#getRuntimeResourceSnapshot()` now return a promise; await them. Pivot tables no longer show saved values without computing them: they compute once the `pivot` family loads. See [Upgrade to 0.8.0](https://www.sheetwrite.dev/docs/start/upgrade-to-0-8-0/).

- [#1687](https://github.com/chh-ay/sheetwrite/pull/1687) [`5b452fb`](https://github.com/chh-ay/sheetwrite/commit/5b452fbe082b325bfb3a4a24b016a01e13fc103b) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine refuses the formulas Excel refuses at entry, as typed entry already did: a call of a built-in function with too few or too many arguments, an incomplete pair (`=COUNTIFS(A1:A9)`), or a value where a reference must be (`=COUNTIF(1,1)`, `=ROW({1})`). Such a formula behaves as one that does not parse: an API call or snapshot keeps it and its cell shows `#VALUE!`. XLSX import drops it and keeps the cell's saved value, and XLSX export writes the cell's value instead, each with the new `formula-loss` warning, as Excel removes such a formula from a workbook it opens. The rules come from the formula contract inventory, read by the engine's build and by formula help; `FormulaArgumentMetadata` gains `paired` and `refusesValues`. The inventory now matches Excel 16.0's entry rules for `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA`, `IF`, `TEXTSPLIT`, `PROB`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, `SORTBY`, `AGGREGATE` and `COUNTBLANK`.

- [#1753](https://github.com/chh-ay/sheetwrite/pull/1753) [`6946a19`](https://github.com/chh-ay/sheetwrite/commit/6946a192d05f212e43eccd5d9f89995c122e7b08) Thanks [@chh-ay](https://github.com/chh-ay)! - The analysis engine adds `FORECAST.ETS`, `FORECAST.ETS.CONFINT`, `FORECAST.ETS.SEASONALITY` and `FORECAST.ETS.STAT`, Excel's exponential-smoothing forecasts with seasons, data completion and aggregation. Excel does not publish its method, so the functions follow rules found by testing Excel and verified bit for bit: forecasts, statistics and detected season lengths match Excel on all 174 recorded values and on 99.9% of 6,250 random series. The Excel function coverage page lists what can still differ, chiefly the last digits of `FORECAST.ETS.CONFINT`, which depend on Excel's own normal quantile.

- [#1688](https://github.com/chh-ay/sheetwrite/pull/1688) [`b1d894f`](https://github.com/chh-ay/sheetwrite/commit/b1d894f6718c9b7660edc7c4d9931fd2d784dc29) Thanks [@chh-ay](https://github.com/chh-ay)! - **Visible change: a loading value is now `#GETTING_DATA`, Excel's name for it, in place of `#LOADING!`.** A formula whose engine family or datasource cells have not loaded yet has the value `#GETTING_DATA`: `getCell` returns it, `ERROR.TYPE` gives 8 for it, and the grid still paints the loading bar where its text would be. Code that compared a value with `"#LOADING!"` compares it with `"#GETTING_DATA"` now.
  
  Typing `#SPILL!`, `#CALC!` or `#GETTING_DATA` into a cell, in any letter case, stores that error value, as Excel does: `ERROR.TYPE` gives 9, 14 and 8, and `CellErrorCode` names all three. A typed `#GETTING_DATA` shows its text, not the loading bar, and a screen reader reads it as written. A formula may contain `#GETTING_DATA`, while Excel refuses `=#SPILL!` and `=#CALC!` when they are entered, and so does the grid.
  
  An error value too wide for its cell shows a run of `#`, as a number does and as Excel shows `#########` for `#GETTING_DATA` at the default column width. An error value no longer spills over empty cells beside it.

- [#1484](https://github.com/chh-ay/sheetwrite/pull/1484) [`897815a`](https://github.com/chh-ay/sheetwrite/commit/897815a0a47fdfd2c466b5307a395e694bf23413) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables gain Excel's Show Values As, grouping, calculated fields and sort by value, computed by the engine's `pivot` family. A value field's `showValuesAs` shows its cells as % of Grand Total, % of Column Total, % of Row Total, % Of, % of Parent Row, Column or Total, Difference From, % Difference From, Running Total In, % Running Total In, Rank Smallest to Largest or Largest to Smallest, or Index, with Excel's base field and base item (including (previous) and (next)); shares show as `0.00%` unless the field has its own number format. A definition's `groups` add grouped fields (`PIVOT_GROUP_FIELD_BASE + g`): dates by years, quarters, months, days, runs of days, hours, minutes or seconds with Excel's items (`2024`, `Qtr1`, `Jan`, `1-Jan`, `<1/1/2024`), number ranges (`0-9`, `10-19`), and Group Selection's named groups. `calculatedFields` add formulas over other fields' sums, such as `=(Revenue - Cost) / Revenue`, which value fields name by `PIVOT_CALCULATED_FIELD_BASE + c`; totals evaluate the formula on their own sums, as in Excel. A sort's `byValue` orders a field's items by a value field in the Grand Total or a chosen column. `getPivotFields` reports each number field's `automaticDateGroups`, the parts Excel's automatic date grouping adds when a date field goes to Rows or Columns.

- [#1559](https://github.com/chh-ay/sheetwrite/pull/1559) [`e323540`](https://github.com/chh-ay/sheetwrite/commit/e32354043c8865ec29848dd05c675d50a9148a8b) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivots expand and collapse their items as Excel's do: the +/- buttons before an outer item's label, a double-click on the label, and Expand/Collapse in the PivotTable menu (Expand, Collapse, Expand Entire Field, Collapse Entire Field, Collapse to and Expand to a field). `PivotDefinition.showExpandButtons: false` hides the buttons, and XLSX files keep it as `showDrill`. Typing over an item's label names the item, and over Row Labels, Column Labels or a field's caption renames it. Show Details, the PivotTable menu and Generate GetPivotData read every report layout. On a phone the field list opens only from Show Field List, so selecting a pivot cell leaves the sheet in view.

- [#1579](https://github.com/chh-ay/sheetwrite/pull/1579) [`94394cb`](https://github.com/chh-ay/sheetwrite/commit/94394cb6d83111b203caa1c93590f3375d77f1c8) Thanks [@chh-ay](https://github.com/chh-ay)! - Typing the name of another item of the same field over a pivot item's label moves that item there, as in Excel, and the field keeps the order as `PivotFieldSettings.itemOrder` until a sort replaces it. XLSX files keep the order as Excel's manual item order, which import now reads instead of keeping such pivots as opaque parts. Expand, or a double-click, on an item of the innermost field opens Excel's Show Detail dialog, which adds the chosen field as the innermost field, shown under that item only.

- [#1543](https://github.com/chh-ay/sheetwrite/pull/1543) [`5a020a4`](https://github.com/chh-ay/sheetwrite/commit/5a020a438227f4318c291d68d1e2c92d8f89d679) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables lay out like Excel's report layouts. `PivotDefinition.layout` adds `"outline"`; `subtotals` takes `"top"` or `"bottom"`, and a subtotal at the bottom reads "<item> Total" (also in tabular form, which said "Total"); `repeatLabels` and `blankRows` are Excel's Repeat All Item Labels and Blank Rows; `fields` holds each field's Field Settings (custom name, Subtotals Automatic or None, layout, subtotals at the top, repeated labels, a blank line after each item, a page break after each item); `valuesOnRows` and `valuesPosition` move Σ Values to the rows; `emptyCellText`, `errorText` and `compactIndent` are PivotTable Options' "For empty cells show", "For error values show" and "When in compact form indent row labels"; `showFieldHeaders`, `rowHeaderCaption` and `columnHeaderCaption` set the header captions; `itemNames` renames items and `collapsed` collapses them. A field in the Filters area shows as a report filter row above the report, with "(All)", its one item or "(Multiple Items)" and a dropdown to pick items. An empty item shows as "(blank)", listed last, and an outer column item labels only the first column of its block. An empty pivot reserves Excel's 18 × 3 placeholder box. `PivotResultView.pageRows` counts the report filter rows, which `headerRows` includes.

- [#1523](https://github.com/chh-ay/sheetwrite/pull/1523) [`f072a97`](https://github.com/chh-ay/sheetwrite/commit/f072a971b652be45a171eff4ff7477f970550ea2) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot value fields add Excel's Product, StdDev, StdDevp, Var and Varp summaries (`PivotAggregation` `"PRODUCT"`, `"STDEV"`, `"STDEVP"`, `"VAR"`, `"VARP"`), captioned "StdDev of Sales" as Excel does; XLSX reads and writes them. A value-filtered pivot (Top 10 and Value Filters) updates on a source edit instead of building again: at 100,000 source rows an edit takes about 0.015 ms instead of about 50 ms.

- [#1700](https://github.com/chh-ay/sheetwrite/pull/1700) [`294cb72`](https://github.com/chh-ay/sheetwrite/commit/294cb723d2ef3c4f3b53618bfe3363f4a5a61f61) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting and AutoFill take Excel's custom lists. The Sort dialog's Order list ends in Custom List…, which opens Excel's Custom Lists dialog with the built-in day and month lists and the user's own: text in the chosen list sorts in its order before every other value, or after them in reverse. A sort key's new `customList` does the same in code and exports to XLSX. `config.customLists` holds the user's lists, which AutoFill continues too, and the `custom-lists-change` event (`onCustomListsChange` in the adapters) reports the lists the user adds, edits or deletes. AutoFill also takes the letter case of a list entry from its first two letters, as Excel does: `mOn` fills `tue`, `MOn` fills `TUE`.

- [#1529](https://github.com/chh-ay/sheetwrite/pull/1529) [`89ffa3d`](https://github.com/chh-ay/sheetwrite/commit/89ffa3dcbcd67a8a7ef1e12533a93be077f725e6) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine can hold a typed error constant, such as `#N/A`, as a cell's value, as Excel does: `CellStore.setError` writes one by its error slot, and packed block writes take the new error kind with the slot as the entry's number. A typed error is an error value to every reader: `ISERROR`, `ISNA` and `ERROR.TYPE` see it, `SUM` and `SUMPRODUCT` return it, criteria such as `COUNTIF(range, "#N/A")` match it, sorts and filters treat it as an error, and windows show its code. It is no formula. The cell kind values change: an error is kind 4, and a formula moves from 4 to 8.

### Patch Changes

- [#1580](https://github.com/chh-ay/sheetwrite/pull/1580) [`431feac`](https://github.com/chh-ay/sheetwrite/commit/431feac58d98f044ef63e9b2f7c6b961e473bd3c) Thanks [@chh-ay](https://github.com/chh-ay)! - LET, function calls and formula parsing no longer pay for LAMBDA, REGEX and the analysis functions when a formula does not use them. The engine keeps that code out of line, checks a function argument's shape only when the parser could not, and records REGEX calls while it parses instead of scanning every stored formula's text.

- [#1535](https://github.com/chh-ay/sheetwrite/pull/1535) [`734f533`](https://github.com/chh-ay/sheetwrite/commit/734f53328c0907a381db960af4e6da132414faff) Thanks [@chh-ay](https://github.com/chh-ay)! - Some statistical functions now return the errors Microsoft documents for them. `CRITBINOM` returns `#NUM!` for an alpha of 0 or 1, as `BINOM.INV` already did. `SKEW.P` returns `#DIV/0!` for fewer than three values. `TRIMMEAN`, `PERCENTILE.EXC`, `QUARTILE.EXC`, `PERCENTRANK.INC` and `PERCENTRANK.EXC` ignore text in a one-cell data reference, as they do in a range, so `=TRIMMEAN(A1,0.2)` is `#NUM!` when A1 holds the text `"2"`.

- [#1664](https://github.com/chh-ay/sheetwrite/pull/1664) [`79075f9`](https://github.com/chh-ay/sheetwrite/commit/79075f97377b722cb4fb6ac6310ce34a34f4288c) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the checks that tell whether an expression evaluates to an array move into their own module. No behaviour change.

- [#1567](https://github.com/chh-ay/sheetwrite/pull/1567) [`86b087f`](https://github.com/chh-ay/sheetwrite/commit/86b087fd834324f049aa41542e567f7d72914d89) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula whose cached result is an error reads that error from its calculated slot, which holds the error kind since typed error values ([#1460](https://github.com/chh-ay/sheetwrite/issues/1460)). Before, that read assumed the error always came with separate error metadata and would abort the engine when it didn't. No result changes.

- [#1665](https://github.com/chh-ay/sheetwrite/pull/1665) [`39c9236`](https://github.com/chh-ay/sheetwrite/commit/39c92366665952f240527d705d9ea426b97a55e7) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: inserting and deleting rows and columns of a sheet's cells moves into its own module. No behaviour change.

- [#1569](https://github.com/chh-ay/sheetwrite/pull/1569) [`35b2f1e`](https://github.com/chh-ay/sheetwrite/commit/35b2f1ec4db49d635dd1fe5defc1d25e7e3c6bc3) Thanks [@chh-ay](https://github.com/chh-ay)! - A conditional format can cover several areas, as Excel's Applies to lists them: `ConditionalFormatRule.ranges` holds the areas after `range`. The rule's formulas are written for its first area's top-left cell, and top, average, duplicate and unique rules, colour scales, data bars and icon sets read all its areas together. XLSX import keeps a `sqref` with several areas as one rule and export writes the same `sqref`, where import used to split it into one rule per area. Inserting and deleting rows and columns, cutting and pasting move each area, and pasting over part of a rule keeps the rest of its areas as one rule.

- [#1485](https://github.com/chh-ay/sheetwrite/pull/1485) [`2aafa3a`](https://github.com/chh-ay/sheetwrite/commit/2aafa3ac3783b9bae872cc4e4bd347ada8ecec66) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional formats cover Excel's rule types. New predicates: `compare` (Excel's Cell Value rule with all eight operators, and numbers or formulas such as `=$B$1` as operands), `text` (does not contain, begins with, ends with), `noBlanks`, `errors`, `noErrors`, `date` (A Date Occurring), `top` (Top/Bottom N or N %), `average` (above or below, or by standard deviations), `duplicates` and `unique`. Colour scales, data bars and icon sets are drawn in the cell as Excel draws them: a two- or three-colour scale fills the cell, a data bar grows from the left or from an axis for negative numbers, and an icon from any of Excel's 20 icon sets sits at the cell's left, with custom icons and Show Value off. Top, average, duplicate and scale rules read their whole range, not only the cells on screen. A sheet holds up to 65,536 rules where it held 32 (`MAX_CONDITIONAL_FORMAT_RULES`).
  
  XLSX import reads every one of these rule types, joined to their Excel 2010 (x14) extensions, where it dropped them with a `format-loss` warning before, and export writes them back, with the x14 extension for data bars and for x14 or custom icon sets. A `cellIs` rule with `between`, `notBetween`, `notEqual`, `>=` or `<=`, or with a reference or formula as its operand, imports as `compare`.

- [#1594](https://github.com/chh-ay/sheetwrite/pull/1594) [`582b036`](https://github.com/chh-ay/sheetwrite/commit/582b0361715d27453121cc4ae67a7367f2189a52) Thanks [@chh-ay](https://github.com/chh-ay)! - Function calls in formulas are faster, most visibly in conditional-format formula rules read across a window: a call reuses the argument list of the call before it instead of allocating one, and the argument helpers every call takes are inlined again in the engine that carries every function.

- [#1721](https://github.com/chh-ay/sheetwrite/pull/1721) [`3af2411`](https://github.com/chh-ay/sheetwrite/commit/3af24113b24f45e4d28d3bcfcd7792083a877021) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: date arithmetic in the engine and the query steps names its rounding. No behaviour change.

- [#1740](https://github.com/chh-ay/sheetwrite/pull/1740) [`ae26679`](https://github.com/chh-ay/sheetwrite/commit/ae266796a85be45adf1ff91279170ae33623f8ae) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the Rust crates deny functions with several flag arguments. No behaviour change.

- [#1711](https://github.com/chh-ay/sheetwrite/pull/1711) [`95226db`](https://github.com/chh-ay/sheetwrite/commit/95226db2ad8725427d2d83e23f6e4c22a15d7fdf) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the Rust crates deny lossless casts written with `as`, struct literals out of field order, casts to the type a value already has, lifetimes named for one use, and unexplained enum size differences. No behaviour change.

- [#1706](https://github.com/chh-ay/sheetwrite/pull/1706) [`1ba989c`](https://github.com/chh-ay/sheetwrite/commit/1ba989c8a31aa382378ebd19a5903fa74e11bc06) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the Rust crates deny functions with more than five arguments. No behaviour change.

- [#1672](https://github.com/chh-ay/sheetwrite/pull/1672) [`eea292c`](https://github.com/chh-ay/sheetwrite/commit/eea292c480dbd700175024849cf2a172b1b87caa) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the walk that finds the formulas an edit affects moves into its own module. No behaviour change.

- [#1657](https://github.com/chh-ay/sheetwrite/pull/1657) [`17b8745`](https://github.com/chh-ay/sheetwrite/commit/17b874538d09ef62d2e8e4a2fd60a6606a160739) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the dependency index builds and patches its range readers in named steps: the batch in place or by rebuilding the groups, then renumbering and inserting intervals; and the initial build's exact columns, range groups and per-sheet intervals. No behaviour changes.

- [#1492](https://github.com/chh-ay/sheetwrite/pull/1492) [`2dacda5`](https://github.com/chh-ay/sheetwrite/commit/2dacda5b6ff07607b5d95fb65b688c9a3175506b) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal cleanup with no behaviour change: `SheetwriteErrorCode` and `SheetwriteErrorOperation` are now derived from `SHEETWRITE_ERROR_CODES` and `SHEETWRITE_ERROR_OPERATIONS`, and formula-assist reads column letters with core's `labelToCol`.

- [#1650](https://github.com/chh-ay/sheetwrite/pull/1650) [`b87a679`](https://github.com/chh-ay/sheetwrite/commit/b87a679d3edecfd2c22b61a2ae92cfda629d04dc) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the statistical distribution functions are evaluated by one function per distribution family instead of one 280-line function. No behaviour changes.

- [#1744](https://github.com/chh-ay/sheetwrite/pull/1744) [`ca4553c`](https://github.com/chh-ay/sheetwrite/commit/ca4553c1bbd4349c7d4cd97a867706be9c0f2458) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: two more engine branch chains read without an else-if. No behaviour change.

- [#1712](https://github.com/chh-ay/sheetwrite/pull/1712) [`2229eca`](https://github.com/chh-ay/sheetwrite/commit/2229eca7d78d575822edc96d0aedc6fa5a203fd2) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: every `else if` chain in the engine ends in an `else` that names the remaining case. No behaviour change.

- [#1652](https://github.com/chh-ay/sheetwrite/pull/1652) [`0da2a68`](https://github.com/chh-ay/sheetwrite/commit/0da2a689f6d38ca7931cafef3d57ef06c5365dad) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine's storage, query, pivot, window and formula-writing code now passes related values together: a paged sheet's shape, a text search's options, a cell reference's parts, a moved column's cells and the place a range write lands. Long functions are split into their steps: block writes check their input before they change any cell, the formula writer has one writer per kind of node, and the memory transfer reads and writes one section at a time. Behaviour is unchanged.

- [#1725](https://github.com/chh-ay/sheetwrite/pull/1725) [`89a5d88`](https://github.com/chh-ay/sheetwrite/commit/89a5d88104f55d27921664a07c8afcf67f3bc845) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: engine bindings use words instead of abbreviations. No behaviour change.

- [#1635](https://github.com/chh-ay/sheetwrite/pull/1635) [`d5d7c55`](https://github.com/chh-ay/sheetwrite/commit/d5d7c55f002aa7c7d53c6aa595b0fbc17e165fb5) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes a function passed by its name, such as `SUM` in `=GROUPBY(A2:B9,C2:C9,SUM)` or `ABS` in `=MAP(A1:A3,ABS)`, as Excel stores it: `_xleta.SUM`. Excel showed `#NAME?` for these formulas before, because it read the bare name as an undefined name. Import reads `_xleta.` back as the plain name.
  
  TRIMRANGE is written as `_xlfn.TRIMRANGE`, as Excel stores it, so Excel no longer shows `#NAME?` for it.

- [#1596](https://github.com/chh-ay/sheetwrite/pull/1596) [`7418345`](https://github.com/chh-ay/sheetwrite/commit/7418345296354573fb16b4756e363844bd3bd28b) Thanks [@chh-ay](https://github.com/chh-ay)! - Recalculation is faster again on Safari and other JavaScriptCore hosts. Since every function computes by default, recalculation there was 3–8% slower, though no formula's path had changed. The evaluator now routes function calls outside the function that every cell reference, number and operator passes through.

- [#1646](https://github.com/chh-ay/sheetwrite/pull/1646) [`5d9ff3c`](https://github.com/chh-ay/sheetwrite/commit/5d9ff3c826c46d85e269be682004ea4e8d40511e) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the engine's function-call layer takes the evaluation's sheet and call depth as one value, so 44 functions no longer take more than five arguments. No behaviour changes.

- [#1656](https://github.com/chh-ay/sheetwrite/pull/1656) [`32721fc`](https://github.com/chh-ay/sheetwrite/commit/32721fc8e8ff46d2926f4ae6a0bc648144950cfd) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the criteria and reference function families call one method per function, the database functions gather matching records in a named tally, and the engineering math dispatcher calls one function per rule. No behaviour changes.
  
  The regression fit behind LINEST, LOGEST, TREND and GROWTH runs as named phases: centering the data, a QR factor that drops dependent columns, back substitution, and the statistics.
  
  LET expansion keeps its state in one `LetExpansion`, with each binding a named `LetBinding`, instead of threading a tuple list and two counters through every call.

- [#1726](https://github.com/chh-ay/sheetwrite/pull/1726) [`b3ee335`](https://github.com/chh-ay/sheetwrite/commit/b3ee3352b036f28af3c028c66705889d62aa7c25) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: three engine areas move into their own modules. No behaviour change.

- [#1655](https://github.com/chh-ay/sheetwrite/pull/1655) [`444b2e3`](https://github.com/chh-ay/sheetwrite/commit/444b2e351385d51c0d209df682314f2a88fe1bb7) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: lookups take their key and search modes as one query, GROUPBY and PIVOTBY take each axis's order and each aggregated cell as named values, and the spill staleness search returns its result instead of writing through an argument. No behaviour changes.
  
  Long evaluator functions are split into named steps: the math, date and lambda-helper dispatchers call one function per rule, GROUPBY compares groups in separate nested and flat steps, TREND and GROWTH predict in `Fit::predict`, and the reshape size estimates have one function per family.

- [#1666](https://github.com/chh-ay/sheetwrite/pull/1666) [`e0ae8ad`](https://github.com/chh-ay/sheetwrite/commit/e0ae8ad9e7d6568fe81b9874618333f8fb706bd1) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the recalculation entry points and result write-back move from the evaluator's root module into its recompute module. No behaviour change.

- [#1651](https://github.com/chh-ay/sheetwrite/pull/1651) [`a717ccc`](https://github.com/chh-ay/sheetwrite/commit/a717ccc1fcc0209aeb5aca447ad16af1b543d1c7) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: PMT, IPMT, PPMT and RATE take their loan terms as one value, XNPV and XIRR their dated cash flows, and the dependency depth walk its inputs, so four more engine functions take at most five arguments. No behaviour changes.

- [#1469](https://github.com/chh-ay/sheetwrite/pull/1469) [`303a8c1`](https://github.com/chh-ay/sheetwrite/commit/303a8c1ebff0d98b4b65f51dce626ea0630025ac) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas coerce values as Excel does in more places:
  
  - Empty or blank text is not a number: `=""+1`, `=IF(A1="","",A1)*2` with an empty A1, and `=SUM("",1)` return `#VALUE!` where they returned a number.
  - AND, OR and XOR skip text and empty cells in a reference or an array, and return `#VALUE!` when no logical value is left, as Microsoft's pages say: `=AND(A1,TRUE)` is `TRUE` when A1 holds text, and `=AND()` and `=OR()` are `#VALUE!` where they were `TRUE` and `FALSE`. A bad value written as an argument is `#VALUE!` even after a `FALSE`.
  - TRANSPOSE, SORT, UNIQUE, TAKE, DROP, CHOOSECOLS, CHOOSEROWS and FILTER read one cell or one value as a 1×1 array: `=TRANSPOSE(A1)` and `=SORT(5)` return the value where they returned `#VALUE!`.
  - ADDRESS runs once for each cell of a range: `=ADDRESS(A1:A2,2)` spills `$B$1` and `$B$2`.
  - NUMBERVALUE of empty text, and VALUE of an empty cell, are 0; TEXT formats an empty cell as 0; WEEKNUM of serial 0 or an empty cell is 0. These returned errors or empty text.
  - SUMPRODUCT counts text in a one-cell reference as 0, and LARGE, SMALL, PERCENTILE.INC and QUARTILE.INC skip it, as they do in a range.
  - COUNT skips error values and COUNTA counts them, in a range and as an argument, as Microsoft's COUNT and COUNTA pages say: over `{4, #N/A, 8, #DIV/0!}` COUNT is 2 and COUNTA is 4, where both returned `#N/A`. COUNTBLANK and SUBTOTAL's COUNT and COUNTA (2, 3, 102, 103) read errors the same way.
  - `=PI(1/0)`, `=TRUE(1)` and `=NA(1)` return `#VALUE!` without evaluating the argument, as `=TODAY(1)` does.

- [#1691](https://github.com/chh-ay/sheetwrite/pull/1691) [`25a2037`](https://github.com/chh-ay/sheetwrite/commit/25a2037978e72d6b3e09e55aa86c68c2880238bf) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting, AutoFill, Paste Special and Center Across Selection follow Excel:
  
  - A sort puts space and punctuation before text digits, then letters, as Excel's Data › Sort does (Microsoft's sort order table lists the digits first).
  - AutoFill counts up a whole number and a space at the start of text: `1 Apple` fills `2 Apple`, `3 Apple`…, before any number at the end, and without the zero padding of `01 Apple`.
  - Paste Special with Divide gives the error value `#DIV/0!` when a number is divided by a copied 0, not the formula `=1/0`.
  - Center Across Selection stops at a cell that holds empty text: a title centres in its own cell when the next cell holds `""`.

- [#1690](https://github.com/chh-ay/sheetwrite/pull/1690) [`113d94e`](https://github.com/chh-ay/sheetwrite/commit/113d94e8413812c8971e9235c4ef2ab811e1f5b4) Thanks [@chh-ay](https://github.com/chh-ay)! - More functions return Excel's values:
  
  - ASC and DBCS return their text unchanged, as Excel does when the editing language is not a double-byte one.
  - XNPV refuses a rate that is not positive, VDB depreciates a salvage above the cost in the first period, and SERIESSUM raises 0 to the power 0 as POWER does (`#NUM!`).
  - BETA.INV and BETAINV refuse a probability of 1; PERCENTILE, QUARTILE and PERCENTRANK of a text cell, and PERCENTRANK.INC of a value outside the data, give Excel's errors.
  - The coupon, discount, ACCRINT, ACCRINTM and PRICE functions accept a settlement at serial 0 or in early 1900 the way Excel does, and PRICEMAT and YIELDMAT refuse an issue after the settlement.
  - EDATE, EOMONTH, WEEKNUM and ISOWEEKNUM agree with Excel on the serials before March 1900.
  - An empty cell given alone where an array goes is `#VALUE!` to SUMPRODUCT, MODE, MODE.SNGL, MODE.MULT, WRAPCOLS, WRAPROWS, ARRAYTOTEXT and TEXTSPLIT; a text or logical value given directly to SUMPRODUCT counts as 0.
  - TEXTBEFORE and TEXTAFTER of empty text match only an empty delimiter, ARRAYTOTEXT writes an empty cell as nothing in its strict format, and an error given to ARRAYTOTEXT stays an error.
  - TEXT shows the `am/pm` code in capitals however it is written (`=TEXT(0.75,"h:mm am/pm")` is `6:00 PM`), while `A/P` keeps each letter's case.

- [#1692](https://github.com/chh-ay/sheetwrite/pull/1692) [`2671617`](https://github.com/chh-ay/sheetwrite/commit/26716179efbcc15fc26434dd55493583f84e3e7c) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTables group dates and show Difference From as Excel does:
  
  - A date field that the PivotTable Fields list puts on Rows or Columns gets Excel's automatic date grouping. Dates in two or more years group by Years, Quarters and Months, dates in two or more months of one year (a whole year included) by Months and Days, and dates in one month stay daily. Each part is its own grouped field (`Months (Date)`) above the date field, with its items collapsed, so the PivotTable first shows `Jan`, `Feb`, `Mar`. The groups keep Auto bounds, so a refresh keeps them over the new dates. `getPivotFields` reports the same parts in `automaticDateGroups`.
  - Difference From counts a missing value as 0 on either side: a region without Q2 sales, after one with 20, shows `-20`, not `#NULL!`. A base item that lacks the cell's inner item still gives a blank cell, and % Of and % Difference From keep `#NULL!` for a cell without values.

- [#1720](https://github.com/chh-ay/sheetwrite/pull/1720) [`154e5d4`](https://github.com/chh-ay/sheetwrite/commit/154e5d47b49a2472bac2cb7861a2f1adb7ec49b9) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: engine functions take named modes and settings instead of flag arguments. No behaviour change.

- [#1560](https://github.com/chh-ay/sheetwrite/pull/1560) [`fdc44d5`](https://github.com/chh-ay/sheetwrite/commit/fdc44d501a1bae1e2e7ecdc5bf0ea5d2b0331c98) Thanks [@chh-ay](https://github.com/chh-ay)! - `TEXT` reads any date or time format code, as Excel does: `=TEXT(40944,"d mmm yyyy")` is `5 Feb 2012` and `=TEXT(0.5,"h:mm AM/PM")` is `12:00 PM`, with day and month names, `A/P`, elapsed `[h]`, `[mm]` and `[ss]`, and fractions of a second. Before, only nine fixed codes worked and any other gave the serial number.
  
  MEDIAN with no numbers is `#NUM!`, as in Excel: with `A1` holding the text `"2"`, which MEDIAN skips because it sits in a reference, `=MEDIAN(A1)` is `#NUM!` instead of `0`.
  
  MDETERM, MAP, BYROW, BYCOL, REDUCE and SCAN read a single number as a 1×1 array: `=MDETERM(5)` is `5` and `=MAP(3,LAMBDA(a,a+1))` is `4` instead of `#VALUE!`.

- [#1634](https://github.com/chh-ay/sheetwrite/pull/1634) [`db562bf`](https://github.com/chh-ay/sheetwrite/commit/db562bf0d3052eddab68f1d970faaa9a85164c8c) Thanks [@chh-ay](https://github.com/chh-ay)! - Fraction formats show what Microsoft 365 Excel shows, in TEXT and in cells:
  
  - A negative number that rounds to zero keeps its sign when the code shows a whole number: `-0.0001` as `# ?/?` is `-0    `, not `0    `.
  - When the fraction rounds away with a fixed denominator, the blanks are as wide as the denominator: `2` as `# ?/2` is `2` and four spaces, and as `# ??/100` it is `2` and seven spaces.
  
  TEXT returns `#VALUE!` when its result would be longer than 255 characters, as Excel does: `=TEXT(1E+255,"0")`, `=TEXT(REPT("a",256),"@")`, and a percent code that takes the number past the largest number, such as `=TEXT(9.99999999999999E+307,"0%")`, which returned `#NUM!` before.

- [#1731](https://github.com/chh-ay/sheetwrite/pull/1731) [`4de7145`](https://github.com/chh-ay/sheetwrite/commit/4de71453ad7f2163aa35292194090416cbc2d9aa) Thanks [@chh-ay](https://github.com/chh-ay)! - GROUPBY, PIVOTBY and PivotTables group and lay out as Excel does.
  
  - A blank, 0, `FALSE` and empty text are four keys, and the blank key comes last however the keys sort. PivotTables keep the same four items, as Excel's do.
  - Headers show only when `field_headers` is 2 or 3. Generated headers read `Row Field 1`, `Column Field 1` and `Value 1`, and PIVOTBY puts its column field names in a row above the column items.
  - Without `total_depth`, both functions add only the grand total, whatever the number of fields. With subtotals, a subtotal row leaves the levels below its key empty, and the grand total reads `Grand Total`.
  - A PIVOTBY row and column with no source rows in common is empty, not 0.

- [#1739](https://github.com/chh-ay/sheetwrite/pull/1739) [`369e91e`](https://github.com/chh-ay/sheetwrite/commit/369e91e473b57681770609160ed9b91e98240de4) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the history and query crates name their bindings with words. No behaviour change.

- [#1751](https://github.com/chh-ay/sheetwrite/pull/1751) [`292f08b`](https://github.com/chh-ay/sheetwrite/commit/292f08b35cb8f2c2b0ab49438039a011811d9dee) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the history and query crates branch in the parent and compute in small leaves. No behaviour change.

- [#1473](https://github.com/chh-ay/sheetwrite/pull/1473) [`9d53505`](https://github.com/chh-ay/sheetwrite/commit/9d53505171b059fae71bc18d20f3e192e1e50434) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas accept Excel's implicit intersection operator `@`, which was a syntax error before: `=@A1:A10` returns the cell in the formula's row, and `=@SEQUENCE(3)` returns the top-left value, as in Excel. XLSX import reads a formula that the file does not mark as a dynamic array the way Excel does, with implicit intersection: `=A1:A10` imports as `=@A1:A10` and returns one value instead of spilling, `=SUM(A1:A3*B1:B3)` as `=SUM(@A1:A3*@B1:B3)`, and Excel's `_xlfn.SINGLE(A1:A10)` reads as `@A1:A10` instead of `#NAME?`. A workbook that an earlier Sheetwrite saved with such a formula opens with `@` where Excel shows it. A legacy array formula (Ctrl+Shift+Enter) imports as a formula that spills from its first cell instead of inert text, and a data table keeps the values Excel saved, its first cell's included. Export writes a formula that reads a range as an array where Excel would intersect it, such as `=SUM(A1:A3*B1:B3)`, as a dynamic array, so Excel computes the same result; it leaves out an `@` that Excel shows anyway and writes any other as `_xlfn.SINGLE`. Export also writes `AVG` and `POW` as `AVERAGE` and `POWER`, which Excel showed as `#NAME?`. `formulasFromXlsx` takes a `legacy` flag for formulas without dynamic-array metadata, `convertXlsxFormulas` takes the same flag after `exporting`, and `XlsxFormulaEngine.convert` takes the direction `"import-legacy"`.

- [#1453](https://github.com/chh-ay/sheetwrite/pull/1453) [`63cad14`](https://github.com/chh-ay/sheetwrite/commit/63cad14c69725ae9893e9d356e21766ce3cbe37b) Thanks [@chh-ay](https://github.com/chh-ay)! - A workbook with Excel slicers or timelines imports and opens again. Excel writes a defined name that holds `#N/A` for each slicer and timeline, such as `Slicer_Region`, and the engine refused it, so the whole workbook failed to load with `invalid named range`. Formulas and defined names now accept error constants such as `#N/A` and `#DIV/0!`, and the `Sheet1!#REF!` that Excel writes for a reference whose cells were deleted, as Excel does: `=#N/A` returns `#N/A` where it returned `#VALUE!` before, and a formula that uses such a name returns the error. XLSX import drops a defined name that a store would still refuse, such as `=Sheet1!Name`, with an `unsupported-feature` warning whose new `name` field names it and whose message gives the reason, and imports the rest of the workbook. `SheetwriteStore.fromSnapshot` still refuses a snapshot with such a name.

- [#1683](https://github.com/chh-ay/sheetwrite/pull/1683) [`7ae7cbf`](https://github.com/chh-ay/sheetwrite/commit/7ae7cbf2ea294700e97b264aa6806844ae16bca1) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: LAMBDA parameter resolution moves into its own module. No behaviour change.

- [#1616](https://github.com/chh-ay/sheetwrite/pull/1616) [`21d67d1`](https://github.com/chh-ay/sheetwrite/commit/21d67d10094a38c85ed3dd7e2decb44e191279da) Thanks [@chh-ay](https://github.com/chh-ay)! - Lookups read their list entries faster again on Safari and other JavaScriptCore browsers. Since cells can hold typed errors, the entry reads of VLOOKUP, XLOOKUP, MATCH and INDEX/MATCH ran 1–4% slower there; the typed error now goes through the same path as an empty cell. Results are unchanged.

- [#1671](https://github.com/chh-ay/sheetwrite/pull/1671) [`7b891ad`](https://github.com/chh-ay/sheetwrite/commit/7b891adcd6e9d770dca738a5028e98c32225d307) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the search behind the lookup functions moves into its own module. No behaviour change.

- [#1495](https://github.com/chh-ay/sheetwrite/pull/1495) [`e9d8dc2`](https://github.com/chh-ay/sheetwrite/commit/e9d8dc27495a25e0d4d4cf0591c13100b650276d) Thanks [@chh-ay](https://github.com/chh-ay)! - Lookups, N and T, and formula entry follow Excel more closely:
  
  - The approximate search of MATCH (1 and -1), VLOOKUP and HLOOKUP with TRUE, and LOOKUP halves over the values of the lookup value's type only, as Excel's does. The text `"2"` no longer matches a number, `=LOOKUP(2,1/(A1:A9="x"),B1:B9)` skips the errors and finds the last match, a mixed list finds the last number or text of the key's type, and among equal values the last one is answered (`=MATCH(1,{1,1,1},1)` is 3, where it was 1). An unsorted list gives where the halving ends, as in Excel, where it gave `#N/A`.
  - N and T of a range read its top-left cell (`=SUM(N(A1:A3))` is A1's number), where they gave `#VALUE!`.
  - SEQUENCE and HYPERLINK run once for each cell of a range; each SEQUENCE element keeps the top-left value of its own sequence, as Excel gives 1 for `=SEQUENCE(5,,{1})`.
  - Enter refuses what Excel refuses, with "There's a problem with this formula": a call of a known function with the wrong number of arguments (`=PI(1)`, `=AND()`) and a value where an argument must be a reference (`=COUNTIF(1/0,">1")`, `=ROW(1)`, `=OFFSET(1,0,0)`). Formula help marks the second kind too. Files and API calls that hold such formulas still load; the cell shows `#VALUE!`, which COUNTBLANK of a value now gives as well.

- [#1759](https://github.com/chh-ay/sheetwrite/pull/1759) [`e17dabd`](https://github.com/chh-ay/sheetwrite/commit/e17dabdcc583ef3604c1cad683dccfa51c6535a9) Thanks [@chh-ay](https://github.com/chh-ay)! - `NORM.S.INV`, `NORM.INV`, `LOGNORM.INV` and `CONFIDENCE.NORM` compute the normal quantile with Wichura's AS 241, which gives Excel's value bit for bit far more often (34% of measured probabilities instead of 3%, and 99% in the tails); elsewhere the results stay within a few units in the last digit. `CONFIDENCE.NORM` takes the quantile of 1 − α/2, as Excel does, so its examples now match Excel exactly.

- [#1595](https://github.com/chh-ay/sheetwrite/pull/1595) [`0f6cff9`](https://github.com/chh-ay/sheetwrite/commit/0f6cff9efb5d9ae4f0a78d49e0caa83d6cbd23b8) Thanks [@chh-ay](https://github.com/chh-ay)! - Sparse and packed block writes, such as snapshot hydration and datasource pages, are as fast as in 0.7.4 again. Since typed error values became a cell kind, the search for an error's slot sat in the per-cell write of every column, which made that write a function call per cell; it now runs only for error entries.

- [#1549](https://github.com/chh-ay/sheetwrite/pull/1549) [`066e219`](https://github.com/chh-ay/sheetwrite/commit/066e219212abf37998a87b377552180eff5c59c0) Thanks [@chh-ay](https://github.com/chh-ay)! - A local edit on a paged sheet that is far from every other edit uses less memory. A 4,096-row dirty block that holds one edit no longer keeps row lists; it gets them when a second edit lands in it. 100 edits 10,000 rows apart on a 1,000,000-row sheet now hold 4,424 bytes of edits, down from 8,224 in 0.7 and 5,679 in 0.6.1. Edits close together keep their layout and memory.

- [#1661](https://github.com/chh-ay/sheetwrite/pull/1661) [`69aa779`](https://github.com/chh-ay/sheetwrite/commit/69aa7790e0c3e7c99c745ec0fa7a6a09bbe2b938) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: a paged sheet's memory transfer moves into its own module. No behaviour change.

- [#1593](https://github.com/chh-ay/sheetwrite/pull/1593) [`7927d0d`](https://github.com/chh-ay/sheetwrite/commit/7927d0d41040738a610b8d42e3e37d2bab98b2da) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula parsing is faster again: an operand without `%` or a call after it no longer passes through the code for values called as a LAMBDA, so the parser keeps it in registers instead of copying it through memory. Removing or renaming a sheet walks a formula for sheet-qualified defined names only when the formula may use a name.

- [#1718](https://github.com/chh-ay/sheetwrite/pull/1718) [`2c274b1`](https://github.com/chh-ay/sheetwrite/commit/2c274b146501d8be55fdc84b9973e1fc2771d10a) Thanks [@chh-ay](https://github.com/chh-ay)! - PivotTables group, sort, name and share caches as Excel does.
  
  - A number grouping's last range takes its end: 0 to 8 by 2 makes `0-1`, `2-3`, `4-5`, `6-8` and `>8`. Over values that are not all whole, a range ends where the next starts (`0-2`, `2-4`).
  - A sort by value in an item of a grouped field, such as the year 2027, now sorts by that item when the sort comes from an Excel file. A saved date or number grouping keeps its items in place in Excel, so the sort reads the item it names.
  - Every saved value field has a name, its caption by default ("Sum of Units", "Sum of Units2"), so Excel heads its values. A Count Numbers field is captioned "Count of Units", as in Excel.
  - PivotTables of one source with the same groupings and calculated fields are saved on one pivot cache, so a slicer connected to all of them filters all of them in Excel.

- [#1574](https://github.com/chh-ay/sheetwrite/pull/1574) [`4ba3576`](https://github.com/chh-ay/sheetwrite/commit/4ba3576a8f29383b1fc630a458ed241a23221416) Thanks [@chh-ay](https://github.com/chh-ay)! - A change to a pivot's filters alone, such as a slicer click, no longer rebuilds the pivot from the start. The engine tests the new keep-lists, date filters and label filters once per source row; when few rows change, as when a Ctrl+click in a slicer brings one item back, only those rows leave or enter their groups. When moving them would cost more than grouping the rows that are left, the pivot is grouped again from that same pass. A pivot whose filters keep fewer than a quarter of its source rows, as after a click that keeps one item, is built again as before, which costs less than the pass.
  
  Pivots take Excel's Date Filters › Between as `PivotDefinition.dateFilters`: each `PivotDateFilter` keeps the source rows whose field holds a date from `start` through `end`, whole days, on any source field. Clear Filter From and the filter glyph of a field button include it.

- [#1471](https://github.com/chh-ay/sheetwrite/pull/1471) [`8bcdd0b`](https://github.com/chh-ay/sheetwrite/commit/8bcdd0b464544a7adfa3100823d0cc1e72cee906) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot tables show Excel's header and its field dropdowns. The header reads as Excel's does: the value field's caption ("Sum of Revenue") in the corner, "Column Labels" above the column items, "Row Labels" above the row items (each field's name in a tabular pivot), and "Grand Total" for the totals. Those header cells have filter buttons, which a click or Alt+Down opens: the AutoFilter dropdown with Select field, Sort A to Z and Z to A, Clear Filter, Label Filters (Date Filters on a date field), Value Filters with Top 10, and the item list with Search. Each choice changes the pivot's definition in one undo step, and a filtered field's button shows the filter glyph. Pivot definitions gain `labelFilters` and `valueFilters`, which the engine applies; value filters rank items among their siblings and leave filtered items out of the totals, as Excel does. XLSX files read and write them as native pivot filters. A value field named like a source field is refused with Excel's "PivotTable field name already exists."

- [#1488](https://github.com/chh-ay/sheetwrite/pull/1488) [`c74ea48`](https://github.com/chh-ay/sheetwrite/commit/c74ea48411079159178d7eb6e0be9341a73b1957) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert › PivotTable works like Excel's Create PivotTable dialog. With one cell selected, the source is the current region around it (the block Ctrl+A selects), not the single cell. The dialog shows that source in a Table/Range box that you can edit: a table name or a range such as `Sheet1!$A$1:$D$20`. It also offers "Use this workbook's Data Model" and "Add this data to the Data Model". A new sheet for the pivot goes to the left of the active sheet. Inserting a second pivot on a dashboard works again; dashboard pivots write no cells, so they never collide. A pivot placed on another pivot's output is refused with Excel's "A PivotTable report cannot overlap another PivotTable report." A pivot with no fields shows Excel's box with its name and "To build a report, choose fields from the PivotTable Field List". When a pivot's output needs more rows or columns than its sheet has, the sheet grows to fit, in the same undo step, instead of showing #SPILL!. The engine's new `pivotExtents` export reports the size each pivot's output needs.

- [#1448](https://github.com/chh-ay/sheetwrite/pull/1448) [`e8b4303`](https://github.com/chh-ay/sheetwrite/commit/e8b430313b95459e59d74d4fd46abb8cfa117e14) Thanks [@chh-ay](https://github.com/chh-ay)! - Pivot row and column labels show their source field's number format, as Excel does: a date field in Rows lists dates instead of serial numbers such as 45662, and currency or percent labels keep their format. A field's format is its first data cell's, else its column's. Compact layout shows every row field in one label column, so the engine's new `pivotRowDepths` export tells which field each output row belongs to. The labels take their format on the grid, in a dashboard's pivot view, in a PivotChart's categories and series names, and in the cells an XLSX export writes for a pivot's output. A native pivot in an exported XLSX file records each field's format on its cache field, as Excel does. Value cells keep their value field's format.

- [#1676](https://github.com/chh-ay/sheetwrite/pull/1676) [`a11d004`](https://github.com/chh-ay/sheetwrite/commit/a11d0040457baeddb0eabdba44fa99da94566122) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the pivot payload decoder moves into its own module beside the field readers. No behaviour changes.

- [#1673](https://github.com/chh-ay/sheetwrite/pull/1673) [`0e5a38d`](https://github.com/chh-ay/sheetwrite/commit/0e5a38d44c26e804457a6e2c7928aff157dc552f) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: a pivot cache's incremental row updates move into their own module. No behaviour change.

- [#1703](https://github.com/chh-ay/sheetwrite/pull/1703) [`83f15f3`](https://github.com/chh-ay/sheetwrite/commit/83f15f388a81aaa2c39ecd854848a9bb8764fcc5) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the `filterRows` rules move into their own module. No behaviour change.

- [#1625](https://github.com/chh-ay/sheetwrite/pull/1625) [`6f3b3cd`](https://github.com/chh-ay/sheetwrite/commit/6f3b3cd8d2e6c47b628feddd93dceb716282de1b) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the engine's query reads (sorting, filtering, lookups and the text, number and logical reads of a cell) decode a formula cell through one resolver. No behaviour changes.

- [#1678](https://github.com/chh-ay/sheetwrite/pull/1678) [`f59f6b4`](https://github.com/chh-ay/sheetwrite/commit/f59f6b43c4f5ba65c66e93475447aba9a5551f82) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the sort keys of the sort and order queries move into their own module. No behaviour change.

- [#1745](https://github.com/chh-ay/sheetwrite/pull/1745) [`80929b5`](https://github.com/chh-ay/sheetwrite/commit/80929b5ead96f2593272c24acab98499ce250c16) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the column aggregates, distinct values, Find and data edges move out of `query.rs` into their own modules. No behaviour change.

- [#1626](https://github.com/chh-ay/sheetwrite/pull/1626) [`eba6b92`](https://github.com/chh-ay/sheetwrite/commit/eba6b92d27eb7304395c05e8fd1363efb36d86a2) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the engine's recalculation pass lives in its own module, split into its steps. No behaviour changes.

- [#1733](https://github.com/chh-ay/sheetwrite/pull/1733) [`cbb3795`](https://github.com/chh-ay/sheetwrite/commit/cbb37950cc02f5b4256ebd18fe241e2753dc374f) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: formula arguments are named `arguments` in the engine. No behaviour change.

- [#1738](https://github.com/chh-ay/sheetwrite/pull/1738) [`8bb9e8b`](https://github.com/chh-ay/sheetwrite/commit/8bb9e8b46399046e9905181082250c833e20cf7f) Thanks [@chh-ay](https://github.com/chh-ay)! - `HSTACK`, `VSTACK`, `TOCOL`, `TOROW`, `WRAPROWS`, `WRAPCOLS`, `EXPAND` and `SORTBY` keep a blank source cell (and a blank `pad_with`) blank inside their array, as Excel does. A spilled blank still shows 0, but a formula that reads the array sees the blank: `ISBLANK(INDEX(HSTACK(A1,B1),1,1))` is TRUE when A1 is empty, and `ARRAYTOTEXT` writes nothing for it, where both saw 0 before.

- [#1517](https://github.com/chh-ay/sheetwrite/pull/1517) [`861fb23`](https://github.com/chh-ay/sheetwrite/commit/861fb2340ce34711a9e2d06e980b230d1280e80e) Thanks [@chh-ay](https://github.com/chh-ay)! - The engines' Rust dependencies are updated. That includes `pin-project-lite` 0.2.19, which replaces the yanked 0.2.17 and fixes its soundness bugs. The engines' code is unchanged.

- [#1649](https://github.com/chh-ay/sheetwrite/pull/1649) [`0d371b1`](https://github.com/chh-ay/sheetwrite/commit/0d371b1a7fdd8edbeffbe27d50ef988d24fed5a5) Thanks [@chh-ay](https://github.com/chh-ay)! - Adds the stricter Rust lint set, a file and module shape check, one module for number conversions and integer division, and compile-time size checks on the hot engine types. No behaviour change.

- [#1515](https://github.com/chh-ay/sheetwrite/pull/1515) [`ee68970`](https://github.com/chh-ay/sheetwrite/commit/ee68970c9338f7a9c84286c521a09331bc3f5262) Thanks [@chh-ay](https://github.com/chh-ay)! - The engines are built with Rust 1.100.1 and wasm-bindgen 0.2.130 (was 1.99.0 and 0.2.125). No API change. The generated bindings now free the memory of earlier arguments when a later argument of the same call fails to convert, and return strings and arrays from the engine without an extra copy.

- [#1465](https://github.com/chh-ay/sheetwrite/pull/1465) [`8fd2f1a`](https://github.com/chh-ay/sheetwrite/commit/8fd2f1a9bc8e05562ee7e4d1072c2397ac7f4bff) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula can read a name scoped to another sheet through that sheet, as in Excel: `=OStrip1!FOREX` or `='5 Day Roll'!RollLiquids` reads the sheet's own name, then the workbook's. Before, such a formula did not parse and showed `#VALUE!`, also in an imported XLSX file. The formula follows a rename of the sheet, in a cell and in a defined name's formula, and reads `#REF!` once the sheet is deleted. The name box goes to a sheet-qualified name too.

- [#1682](https://github.com/chh-ay/sheetwrite/pull/1682) [`13f88f4`](https://github.com/chh-ay/sheetwrite/commit/13f88f40aa6b5796cf07a1b8040090a7b07babfc) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the store's spill queries and settings move into their own module. No behaviour change.

- [#1493](https://github.com/chh-ay/sheetwrite/pull/1493) [`00f9d19`](https://github.com/chh-ay/sheetwrite/commit/00f9d197ce17d3ef9a3c6cb092e47e31dd1853fd) Thanks [@chh-ay](https://github.com/chh-ay)! - `DistinctColumn.takeTexts()` documents why it stays public: it is published API, kept beside `takeTextJoined()` and `takeTextLengths()` for engine hosts. No behaviour change.

- [#1663](https://github.com/chh-ay/sheetwrite/pull/1663) [`a536de8`](https://github.com/chh-ay/sheetwrite/commit/a536de8e9d4ef33d814531575a7d2fbcbffb4240) Thanks [@chh-ay](https://github.com/chh-ay)! - The functions that came from Excel's Analysis ToolPak (EDATE, EOMONTH, WORKDAY, NETWORKDAYS, MROUND, QUOTIENT, RANDBETWEEN, the engineering, complex-number, Bessel and security functions, and others) return `#VALUE!` for a reference to more than one cell where they take one value, as Excel does: `=EDATE(A1:A2,1)` is `#VALUE!`, while `=EDATE(A1:A2+0,1)` and `=EDATE({1;2},1)` still return one date for each element. NPV's rate, SUBTOTAL's and AGGREGATE's function number, XLOOKUP's lookup value, RANK.EQ's number, TEXTSPLIT's and REGEXEXTRACT's text, MUNIT's size, MAKEARRAY's counts and REDUCE's initial value now run once for each cell of a range, and each element of a function that returns an array keeps its top-left value. AGGREGATE's functions 1 to 13 return `#VALUE!` for an array or a computed value instead of a reference, as Excel does.

- [#1723](https://github.com/chh-ay/sheetwrite/pull/1723) [`71fe0f2`](https://github.com/chh-ay/sheetwrite/commit/71fe0f2e354e23eae80ff738d188671aac028e30) Thanks [@chh-ay](https://github.com/chh-ay)! - Three formula results now match Excel.
  
  - Unary plus returns its operand unchanged. Text stays text and a blank stays blank: `=+A1` shows `2` as text when A1 holds the text `"2"`, and `=ISBLANK(+A1)` is `TRUE` for an empty A1.
  - `TYPE` of a range, or of a call that makes an array, is 64: `=TYPE(ABS(C1:C2))` is 64, as `=TYPE(C1:C2)` is.
  - A LET or LAMBDA name that reads as an R1C1 reference inside the sheet (`C1`, `R5`, `RC1`) or that has a `$` is refused when the formula is entered, as Excel refuses `=LAMBDA(C1,C1+1)(2)`. Other A1-like names, such as `R1C1`, are still taken.

- [#1521](https://github.com/chh-ay/sheetwrite/pull/1521) [`1be9275`](https://github.com/chh-ay/sheetwrite/commit/1be9275f4216cea42f9dd847d5ceda39ec7e1fd4) Thanks [@chh-ay](https://github.com/chh-ay)! - A defined name can refer to a union of areas, as in Excel: `Sheet1!$A$1,Sheet1!$B$2:$B$3`, written without parentheses as Name Manager and XLSX files hold it. The functions that read a union read every area of the name (`SUM`, `COUNT`, `LARGE` and the others), `INDEX` picks an area with `area_num`, `AREAS` counts them, and the name in a value position is `#VALUE!`. XLSX import keeps such a name, where it used to drop it with an `unsupported-feature` warning, and export writes it back as Excel wrote it.

- [#1710](https://github.com/chh-ay/sheetwrite/pull/1710) [`37a45fe`](https://github.com/chh-ay/sheetwrite/commit/37a45fe6ab02a2320ed803a020c50262aebfe8af) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the engine's lint exceptions are `expect` attributes, so each fails the build once its lint no longer fires. No behaviour change.

- [#1754](https://github.com/chh-ay/sheetwrite/pull/1754) [`3128ea0`](https://github.com/chh-ay/sheetwrite/commit/3128ea0dc3da8c35e5f52896520315779cac021d) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: engine names col, cols and idx become column, columns and index. No behaviour change.

- [#1757](https://github.com/chh-ay/sheetwrite/pull/1757) [`d11bac8`](https://github.com/chh-ay/sheetwrite/commit/d11bac89a08ff28c7fe79c2b9ed19d91c45d50e0) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: engine integer divisions name their rounding. No behaviour change.

- [#1750](https://github.com/chh-ay/sheetwrite/pull/1750) [`b11b34c`](https://github.com/chh-ay/sheetwrite/commit/b11b34c607f7cf4b6eab9a70dda25e8842c34707) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: the engine's lint exceptions are expectations. No behaviour change.

- [#1644](https://github.com/chh-ay/sheetwrite/pull/1644) [`397c3d3`](https://github.com/chh-ay/sheetwrite/commit/397c3d37d9f0860f61a1c3089e959880cf72c880) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine has no `expect` or `panic!` left outside tests, so a broken invariant can no longer stop the engine and lose the workbook in it: each place returns a formula error, falls back to a value the invariant makes unreachable, or is written so the failure cannot happen.

- [#1638](https://github.com/chh-ay/sheetwrite/pull/1638) [`c8d2d71`](https://github.com/chh-ay/sheetwrite/commit/c8d2d71cb5b37e2042e9766e2afdf4b315994c0c) Thanks [@chh-ay](https://github.com/chh-ay)! - VDB, AMORDEGRC, AMORLINC and HYPGEOM.DIST count their periods and successes with an integer, so a count past 2^53 can no longer keep a recalculation running forever. The engine's Clippy lints that reached zero are now denied.

- [#1746](https://github.com/chh-ay/sheetwrite/pull/1746) [`6e2929d`](https://github.com/chh-ay/sheetwrite/commit/6e2929d700948353040a4128b5e9189dc1334f3f) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: seven engine areas move into their own modules. No behaviour change.

- [#1709](https://github.com/chh-ay/sheetwrite/pull/1709) [`46f10b7`](https://github.com/chh-ay/sheetwrite/commit/46f10b7707e1ac9ea6942cd41b0bafe0e0c4cdb5) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: paths already in scope lose their redundant `std::`, `crate::` and module qualifiers. No behaviour change.

- [#1497](https://github.com/chh-ay/sheetwrite/pull/1497) [`6b81a48`](https://github.com/chh-ay/sheetwrite/commit/6b81a4851ad07f9d2096e111b5dce8df2c8a095a) Thanks [@chh-ay](https://github.com/chh-ay)! - Aggregates over whole columns work on sheets as tall as Excel's, as in Excel, which has no range-size error. `SUM`, `COUNT`, `COUNTA`, `AVERAGE`, `MIN`, `MAX`, `COUNTIF`, `COUNTIFS`, `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS`, `MINIFS` and `SUMPRODUCT` over ranges of values now read the cells in place with no cell limit; `=SUM(A:E)` on a sheet of 1,048,576 rows returned `#NUM!` before. A function that copies its range values, such as `MEDIAN`, still stops at 4,194,304 cells with `#NUM!`. CSV and TSV import and export accept Excel's 1,048,576 rows and 4,194,304 cells, as XLSX does (both were 1,000,000).

- [#1674](https://github.com/chh-ay/sheetwrite/pull/1674) [`8a374e3`](https://github.com/chh-ay/sheetwrite/commit/8a374e3cef3de68fd88c234d8621790bd8416a66) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal: a window's conditional-format evaluation moves into its own module. No behaviour change.

- [#1466](https://github.com/chh-ay/sheetwrite/pull/1466) [`10e8364`](https://github.com/chh-ay/sheetwrite/commit/10e8364f2c146c48c471e8daadfea1237f7cfcf6) Thanks [@chh-ay](https://github.com/chh-ay)! - An XLSX file exported from a grid or store carries each formula's current value, as Excel writes it: numbers as they are, text with `t="str"`, booleans with `t="b"` and errors with `t="e"`. Protected View, file previews and readers that don't calculate, such as openpyxl with `data_only=True`, showed those cells empty before. A circular reference, which Sheetwrite shows as `#CYCLE!`, is written as 0 with no error, as Excel shows it, and a value still loading is left for Excel to calculate. Excel still recalculates the whole file when it opens it.
  
  Sheets can be as tall as Excel's, 1,048,576 rows: `DEFAULT_SNAPSHOT_RESOURCE_LIMITS.maxRowsPerSheet` was 1,000,000, so a store refused an Excel sheet filled to its last row. A formula can read 4,194,304 range cells, four whole columns at that height, where it gave `#NUM!` past 1,000,000; `=SUM(A:A)` on a sheet of 1,048,576 rows returned `#NUM!` before. XLSX import and export accept 4,194,304 cells by default (`maxCells` was 1,000,000), with 256 MiB per ZIP entry and 512 MiB in total (64 and 256 MiB before), and a snapshot can hold 512 MiB of JSON (64 MiB before), so such a workbook also loads in a store. `maxXmlElements` now counts the elements held at once: a worksheet's rows are released as they are read, so a sheet of more than about 700,000 cells no longer fails on it. Importing 4,194,304 numbers and loading them in a store peaks at about 1.6 GB of memory.

- [#1686](https://github.com/chh-ay/sheetwrite/pull/1686) [`6a347ef`](https://github.com/chh-ay/sheetwrite/commit/6a347ef96478d990177c30db762647f6be2c9c08) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export marks the formulas that Excel calculates every time it calculates as Excel saves them, `ca="1"`, with `aca="1"` too on a dynamic array: volatile formulas (`NOW`, `TODAY`, `RAND`, `RANDBETWEEN`, `OFFSET`, `INDIRECT`, `CELL` and `INFO`, nested too), circular references, blocked spills, and every formula that reads one of them. The engine finds them in one walk of the dependency graph.

- [#1617](https://github.com/chh-ay/sheetwrite/pull/1617) [`94f3f2c`](https://github.com/chh-ay/sheetwrite/commit/94f3f2c9a8facbc335e1966e2275d224308bb0eb) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export reads each formula once: the new engine export `exportXlsxFormulas` and its helper `formulasForXlsxExport(engine, formulas)` return the XLSX spelling and the dynamic-array formulas together, and core's `XlsxFormulaEngine` has the matching `exportFormulas(formulas)`. Export no longer calls `convertXlsxFormulas` and `xlsxArrayFormulas` on the same formulas.

- [#1685](https://github.com/chh-ay/sheetwrite/pull/1685) [`070cc77`](https://github.com/chh-ay/sheetwrite/commit/070cc77ce9b44f2f759402a5198d664580c64962) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export writes `#SPILL!`, `#CALC!` and `#GETTING_DATA` as Excel 365 saves them, so Excel opens the file without repairing it. A typed or calculated `#SPILL!` or `#CALC!` is written as `#VALUE!` with a rich value that holds the error, and for a formula, why it shows it: the size a blocked spill would cover and whether a merge, a table or the sheet's edge blocks it, why a `#CALC!` has no result, or that the error came from another cell. A typed `#GETTING_DATA` is written as `#N/A`. An error that a spill shows in the cells it covers is written as an error, not as text. The `xl/metadata.xml` part is built for each file, with dynamic arrays first and rich values second, as Excel writes it. Import reads Excel's rich `#SPILL!` and `#CALC!` back as those errors.

- [#1681](https://github.com/chh-ay/sheetwrite/pull/1681) [`ca6edc9`](https://github.com/chh-ay/sheetwrite/commit/ca6edc94a79c992bbd2222d129f2d61270241373) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula that passes a range to `TRANSPOSE`, such as `=SUM(TRANSPOSE(A1:B2))`, is now written to XLSX as a dynamic array, as Excel saves it. Before, it was written as a legacy formula, and Excel showed `#VALUE!` because legacy evaluation intersects `TRANSPOSE`'s argument. A legacy formula from a file reads that way too, as `=SUM(TRANSPOSE(@A1:B2))`, as Excel shows it.

## 0.7.4

### Patch Changes

- [#1437](https://github.com/chh-ay/sheetwrite/pull/1437) [`d9b882a`](https://github.com/chh-ay/sheetwrite/commit/d9b882af88ca8250a489a3705df297c78d5888b7) Thanks [@chh-ay](https://github.com/chh-ay)! - `PIVOTBY` and `GROUPBY` show nothing, as Excel does, in the cells of their result that hold no label: the corner above the row labels when there are no field headers, and the lower-level labels of a total row. They showed 0 before.

## 0.7.3

No changes in this release.

## 0.7.2

### Patch Changes

- [#1387](https://github.com/chh-ay/sheetwrite/pull/1387) [`11bc305`](https://github.com/chh-ay/sheetwrite/commit/11bc30509f4a641b73b224dc76b8df11e6f59dca) Thanks [@chh-ay](https://github.com/chh-ay)! - Call the engine directly with plain values. `setSparseCells`, `setBlockCells` and `setColumnBlockCells` write cells with one string per cell, as `setSparseBlock` took them in 0.6, and `formulasToXlsx`, `formulasFromXlsx` and `arrayFormulaIndices` take a list of formulas and return every formula in input order. They build the UTF-8 buffers, offsets and UTF-16 ends that the raw `CellStore` methods and formula functions take; the raw calls stay as the low-level transport, and `packTexts` builds their text buffer. Core builds its block text and XLSX formula batches with the same functions.

## 0.7.1

No changes in this release.

## 0.7.0

### Minor Changes

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter dropdown counts rows. Each value shows how many rows hold it ("North 12"), as do a date column's years, months and days, and OK counts the rows the choice keeps, live: "OK (12 of 48 rows)". The engine returns the counts with the distinct values, in the same scan. A column whose own filter is a value list no longer scans the column a second time to tick its values.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - The AutoFilter treats a date column as Excel does. A number whose cell has a date format is a date, and a column of mostly dates offers Date Filters. The value list groups dates by year, month and day, and each value shows as its cell shows it (`$39.50`, not `39.5`). Before, only the column's own type and format counted.
  
  Date Filters adds Excel's periods: Tomorrow, Today, Yesterday, the next, this and last week, month, quarter and year, Year to Date, and All Dates in the Period. They are the new `ColumnFilter` kind `{ kind: "dynamic", type }`, typed `DynamicDateFilter`, with Excel's XLSX `dynamicFilter` names; `isDynamicDateFilter(name)` checks a name. XLSX import and export keep them, and export names a value list's numbers by their cells' text.

- [#736](https://github.com/chh-ay/sheetwrite/pull/736) [`2c06012`](https://github.com/chh-ay/sheetwrite/commit/2c0601238ee6b574f66bb10fab3e8a6515a2002b) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's AutoFilter, in the document model. `Grid.setAutoFilter(range)` turns filter buttons on for a range whose first row is the header, and `setAutoFilter(null)` turns them off; with an AutoFilter, column filters hide only the range's rows below the header, so the header, and rows above and below the range, always show. `getAutoFilter()` reads it and `reapplyFilter()` filters again after edits, as Excel's Reapply. The sheet's `autoFilter` saves with the snapshot, syncs to collaborators, follows inserted and deleted rows and columns, and is one undo step.
  
  A new column filter, `{ kind: "custom", join, conditions }`, holds Excel's custom AutoFilter: one or two conditions (equals, does not equal, greater or less than, begins with, ends with, contains, does not contain), joined by AND or OR. They match as COUNTIF criteria do, wildcards and blanks included.
  
  Column filters now keep through inserted and deleted rows, and move with their columns when columns are inserted, deleted or moved; before, any row or column edit cleared them.
  
  XLSX import reads a worksheet `<autoFilter>`, with value lists, custom filters and non-blank filters, instead of dropping it with a warning; rows the filter hid in Excel become filtered rows, not hidden ones. Export writes `<autoFilter>`, the `_xlnm._FilterDatabase` name and, when it comes from a grid or store, the rows the filter hides, so Excel opens the file filtered.

- [#743](https://github.com/chh-ay/sheetwrite/pull/743) [`4b5d9d2`](https://github.com/chh-ay/sheetwrite/commit/4b5d9d22f92abbab7acf55f95ed9f08f5d40bb1b) Thanks [@chh-ay](https://github.com/chh-ay)! - Excel's AutoFilter in the grid. Data › Filter, Ctrl+Shift+L and `grid.actions.toggleAutoFilter()` turn filter buttons on for the table, selected range or current region around the focus cell, and off again. Each header cell of the range shows a button, a funnel when its column is filtered. The button, or Alt+Down on the header cell, opens a dropdown: sort, Clear Filter From, Number, Text or Date Filters with Excel's Custom AutoFilter dialog, and a searchable value list with (Select All) and (Blanks). It lists the values of the rows the other columns' filters keep, as Excel does. The dropdown is a labelled dialog with a multi-select listbox, fully usable from the keyboard, and loads on first open.
  
  Data › Clear and Reapply, `clearFilters()`, `reapplyFilter()` and `filterBySelection()` join the ribbon, and a Filter submenu (filter by the selected cell's value, reapply, clear the column's filter) joins the cell context menu. Filtering keeps the selection on the header, and while a filter or hidden rows hide rows, row headers show the sheet's row numbers, as in Excel.

- [#286](https://github.com/chh-ay/sheetwrite/pull/286) [`a6eefc5`](https://github.com/chh-ay/sheetwrite/commit/a6eefc5842d994b1ebf3ed699c74cc762c87377b) Thanks [@chh-ay](https://github.com/chh-ay)! - Hosts can register synchronous JavaScript functions that formulas call, on the full engine (`@sheetwrite/formulas`). Import `registerFunction(store, metadata, implementation)` and `unregisterFunction(store, name)` from `@sheetwrite/core/functions`; an application that does not import that entry carries none of its JavaScript, and the default engine binary does not change. On the default engine, `registerFunction` throws a `SheetwriteError` with code `optional-backend-unavailable`. A thrown error or a result that is not a number, text, boolean or `null` shows `#VALUE!`. A workbook that calls a function that is not registered shows `#NAME?`. `listFunctions(store)` returns the metadata of the built-in functions of the active engine and of the host functions in one list.

- [#797](https://github.com/chh-ay/sheetwrite/pull/797) [`9571bc1`](https://github.com/chh-ay/sheetwrite/commit/9571bc1cc57ceb07fbb5aef41f6bb50d46003b41) Thanks [@chh-ay](https://github.com/chh-ay)! - Cut and paste moves cells, as Excel's Cut and Paste does. Cut no longer empties its cells: it marks them with a moving dashed border, and the next paste moves their values, formulas, formats, notes, hyperlinks and merged cells with one new `moveCells` document operation. Every formula, defined name and chart that refers to a moved cell follows it, on the same sheet or to another one, and a reference to a cell the paste replaces becomes `#REF!`, as in Excel. A formula inside the moved block keeps pointing at the same cells. Esc, an edit, another copy or a structural change ends the cut. The move is one undo step and syncs as one operation; rebase treats it like a row move. The `"cut"` commit reason is no longer emitted.
  
  The engines add `CellStore.moveCells` and `CellStore.moveCellsLosses`.

- [#834](https://github.com/chh-ay/sheetwrite/pull/834) [`5567f11`](https://github.com/chh-ay/sheetwrite/commit/5567f11476424676b6a48698fadb464667f40194) Thanks [@chh-ay](https://github.com/chh-ay)! - Cut and paste moves validation and conditional-format rules whose range lies inside the cut cells, as Excel does, and undo puts them back. A conditional-format formula follows the moved cells as a moved formula does, and a rule whose whole range the paste lands on goes. A range down to a sheet's last row or column no longer counts as a whole row or column when a cut moves its edge; only one that reaches Excel's sheet edge does.
  
  The engines add `moveFormulaCells`.

- [#478](https://github.com/chh-ay/sheetwrite/pull/478) [`4b705e2`](https://github.com/chh-ay/sheetwrite/commit/4b705e28bf9a003192d234b7e3becd385fe1481b) Thanks [@chh-ay](https://github.com/chh-ay)! - Dashboards show PivotCharts ([#231](https://github.com/chh-ay/sheetwrite/issues/231)). `ChartDefinition.pivot` names a pivot on the same sheet; the chart shows its row items as categories and each value field, for each column item, as a series, without subtotals or totals, as an Excel PivotChart does. The new `DashboardChartItem` (`kind: "chart"`) shows such a chart in a dashboard box, and **Insert › Charts › PivotChart** adds both in one undo step. Slicers filter the chart with its pivot.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Data › Data Validation opens Excel's Data Validation dialog for the selection, with Settings, Input Message and Error Alert tabs, Clear All, and "Apply these changes to all other cells with the same settings". OK applies the rule to the selected cells as one undoable step; a larger rule keeps its other cells. When the selection holds several kinds of rule, or cells with and without one, Excel's question comes first. The command is also `grid.actions.dataValidation()`.
  
  `DataValidationCondition` gains Excel's other Allow choices: `{ kind: "any" }`, `{ kind: "time" }`, `{ kind: "custom", formula }`, and a list whose items come from a range or a defined name, `{ kind: "list", source: "=$H$2:$H$5" }` or `"=Regions"`; the list shows the cells' current values. Comparison bounds may be formulas, such as `"=TODAY()"`. `DataValidationRule.inCellDropdown: false` hides a list's arrow and list, as Excel's "In-cell dropdown" does. Formulas are relative to the rule's top-left cell and follow inserted and deleted rows and columns. A list compares text without case, and a text length rule measures numbers too, as in Excel.
  
  XLSX import and export keep every Data Validation type, formula sources and bounds, and the dropdown flag. Before, formula-based rules and the time, custom and any-value types were dropped.
  
  The engine's `previewFormulaWith` evaluates a formula as if a cell held a given value, without changing the store; a custom rule checks a typed value with it before the value is stored.

- [#343](https://github.com/chh-ay/sheetwrite/pull/343) [`1f2c4b0`](https://github.com/chh-ay/sheetwrite/commit/1f2c4b004364b864901c70303a661146c8e45911) Thanks [@chh-ay](https://github.com/chh-ay)! - Add defined-name formulas and a lazy Name Manager under Formulas › Defined Names in the ribbon, compact ribbon, and toolbar. Names can hold constants, calculated values, references, or a reusable LAMBDA. Saves and deletes use document transactions, undo/redo, and collaboration.
  
  Plain named formulas evaluate in both engines. Named LAMBDA calls require the full engine; the default engine keeps and round-trips definitions but returns `#NAME?` when called. Recursive calls stop at 64 nested calls with `#NUM!`, below Excel's parameter-dependent allowance.
  
  A concurrent structural edit and a named-formula edit conflict and force a document reload. The pending edit remains available for host recovery; it is not rewritten across the remote structural edit.
  
  Keep defined-name formulas and scope in native XLSX. The engine converts Excel's future-function, LET binding, and LAMBDA parameter prefixes without changing quoted text or reference names. Formula-name conversion reuses the document engine or releases a temporary instance; range-only workbooks do not load one.

- [#609](https://github.com/chh-ay/sheetwrite/pull/609) [`d0a0d35`](https://github.com/chh-ay/sheetwrite/commit/d0a0d35b07be55eee33a7fdefe95890989386b75) Thanks [@chh-ay](https://github.com/chh-ay)! - Remove superseded column writers and unused history methods. CI now rejects an engine binding with no package, test or benchmark caller unless its Rust docs give an intentional public-API reason. The scalar setters and `clearCell`, sheet dimensions and window dimensions stay public. Query resource counters stay public because benchmark probes check cache construction and owned-string counts.
  
  Removed: `CellStore.setColumnNumbers`, `CellStore.setColumnStrings` and `CellStore.setColumnStringsPacked`; use `setColumnBlockPacked`, `setBlockPacked` or `setSparseBlock` instead.
  
  Removed: `DiffKernel.clearPage`; consume the page arrays, then call `compare` to start the next page instead. Removed: `DiffKernel.pageLength`; use the length of a returned page array instead.

- [#392](https://github.com/chh-ay/sheetwrite/pull/392) [`c67bb48`](https://github.com/chh-ay/sheetwrite/commit/c67bb489582f6920810aeba2f020ae5d4bec6266) Thanks [@chh-ay](https://github.com/chh-ay)! - More Excel statistics functions ([#277](https://github.com/chh-ay/sheetwrite/issues/277)):
  
  - Both engines add `AVERAGEA`, `MAXA`, `MINA`, `STDEVA`, `STDEVPA`, `VARA` and `VARPA`. A logical value counts as 1 or 0 and text in a reference counts as 0. Text typed as an argument is read as a number. Empty cells are skipped.
  - The full engine adds `BINOM.DIST.RANGE`, `BINOM.INV`, `HYPGEOM.DIST` and `NEGBINOM.DIST` (with the cumulative form), `GAMMALN.PRECISE`, and the current test names `CHISQ.TEST`, `F.TEST`, `T.TEST` and `Z.TEST`.

- [#399](https://github.com/chh-ay/sheetwrite/pull/399) [`b08cb80`](https://github.com/chh-ay/sheetwrite/commit/b08cb80b3d3a29e34336b2c9cf65f4b8fae74840) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines add Excel's information functions `ERROR.TYPE`, `INFO`, `ISEVEN`, `ISODD`, `ISNONTEXT`, `ISREF`, `SHEET` and `SHEETS` ([#278](https://github.com/chh-ay/sheetwrite/issues/278)). `SHEET` and `SHEETS` count every sheet in tab order, hidden sheets too, and recompute when a sheet is added, removed, renamed or moved.
  
  `INFO` returns the sheet count for `"numfile"` and `"Automatic"` for `"recalc"`. It returns `#N/A` for `"directory"`, `"origin"`, `"osversion"`, `"release"` and `"system"`, which describe the desktop program. `STOCKHISTORY` stays unsupported by design, with the other external data functions.

- [#401](https://github.com/chh-ay/sheetwrite/pull/401) [`916b452`](https://github.com/chh-ay/sheetwrite/commit/916b452044664a2753150a7e061c6d08b369f5f4) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines add `LOOKUP` and `TRIMRANGE` ([#280](https://github.com/chh-ay/sheetwrite/issues/280)). `LOOKUP` has the vector form and the array form, which searches the first row of an array wider than it is tall and the first column otherwise. `TRIMRANGE` removes leading and trailing blank rows and columns; a range with no value is `#REF!`, as in Excel.
  
  `GETPIVOTDATA` is not added yet: formulas cannot read pivot results until the pivot API can answer a field and item query.

- [#377](https://github.com/chh-ay/sheetwrite/pull/377) [`d5af8e5`](https://github.com/chh-ay/sheetwrite/commit/d5af8e520ba50789eb70a6eca50c37691a8f3615) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort rows in Excel's sort order. Text compares without case, in Excel's documented character order, and skips apostrophes and hyphens. Errors sort after `FALSE` and `TRUE` and are equal to each other. Blank cells are last in both directions. This changes the order of existing view sorts that have mixed-case text, errors, or blank cells in a descending sort.

- [#391](https://github.com/chh-ay/sheetwrite/pull/391) [`675dd15`](https://github.com/chh-ay/sheetwrite/commit/675dd15b224763ebda96f5f0e06bceee908efcee) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines add 30 Excel math functions ([#276](https://github.com/chh-ay/sheetwrite/issues/276)):
  
  - Trigonometry: `SIN`, `COS`, `TAN`, `COT`, `CSC`, `SEC`, `ASIN`, `ACOS`, `ATAN`, `ATAN2` and `ACOT`.
  - Hyperbolic functions: `SINH`, `COSH`, `TANH`, `COTH`, `CSCH`, `SECH`, `ASINH`, `ACOSH`, `ATANH` and `ACOTH`.
  - Angles: `DEGREES` and `RADIANS`.
  - Numerals: `ROMAN` (all five forms), `ARABIC`, `BASE` and `DECIMAL`.
  - Rounding: `CEILING.PRECISE`, `FLOOR.PRECISE` and `ISO.CEILING`.

- [#500](https://github.com/chh-ay/sheetwrite/pull/500) [`6ec955a`](https://github.com/chh-ay/sheetwrite/commit/6ec955a0d74c229dfc7eeeb61631b02f69b101d4) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas can use the defined names of a linked workbook, as Excel does: `Budget.xlsx!Total`, `'C:\Reports\Budget.xlsx'!Total`, or `[Budget.xlsx]Annual!Total` for a name of one sheet. A name shows the saved values of the cells it refers to, and `#REF!` when the link does not hold it.
  
  - `ExternalLink.names` (type `ExternalLinkName`: `name`, `refersTo` and an optional `sheet`) keeps the names of a link in snapshots. `validateWorkbookSnapshot` checks their shape.
  - The store gives each name to the engine as a defined name spelled as formulas write it (`'[Budget.xlsx]'!Total`), whose references name the link's sheets. Both engines resolve every spelling of a link name to it, without case or folder.
  - XLSX import reads the `definedNames` of each external link part and turns `[1]!Total` into `Budget.xlsx!Total`; before, such formulas were kept as text. Export writes `[1]!Total` and the names back.
  - Change Source and Break Link also cover formulas that use a name of the link.

- [#481](https://github.com/chh-ay/sheetwrite/pull/481) [`7a7ba88`](https://github.com/chh-ay/sheetwrite/commit/7a7ba88f7c7f17b9527aa4384a4073899e0372b7) Thanks [@chh-ay](https://github.com/chh-ay)! - Hosts can update, re-point and break external workbook links ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). The commands load only from `@sheetwrite/core/external-links`, so an application that does not import them carries none of their code:
  
  - `updateExternalLinks(grid, resolve, books?)` asks the host's `ExternalLinkResolver` for the current values of each link, as Excel's "Update Values" does. It saves them in one undoable change and returns a status per link: `updated`, `unavailable` (the resolver gave `null`) or `failed`.
  - `changeExternalLinkSource(grid, book, { book, target })` points the formulas that name a workbook at another one, as "Change Source" does, and keeps the saved values until the next update.
  - `breakExternalLinks(grid, books)` replaces the formulas that read those workbooks with their values and removes the links, as "Break Link" does.
  - `listExternalLinks(grid)` returns the links. The entry also exports the formula-text helpers for external references (`rewriteExternalSheets`, `externalSheetText`, `formulaContainsExternalReference`, `formulaCallsExternalData`), which the XLSX codec now uses.
  
  A new document operation, `{ op: "setExternalLinks"; links }`, replaces the saved values of all links. It is undoable, syncs to collaborators, persists, and is restored with a workbook version. Excel clears Undo after "Update Values" and "Break Link"; Sheetwrite keeps them undoable, and an undo restores both the links and the formulas.
  
  In both engines, a formula that names a linked workbook reads the link as soon as it is added, also when the formula was entered first. `CellStore.removeExternalSheet(book, sheet)` removes a link sheet, and formulas that read it show `#REF!` and keep their text.

- [#451](https://github.com/chh-ay/sheetwrite/pull/451) [`2ef581a`](https://github.com/chh-ay/sheetwrite/commit/2ef581aa7730a70b86f5a1c4887c777f48b233b0) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines hold the cached values of linked workbooks ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). `CellStore.addExternalSheet(book, sheet, columns, rows)` adds a sheet of a linked workbook and returns its handle; the cell setters on that handle set its values. References such as `[Budget.xlsx]Annual!C10` and `SUM('C:\Reports\[Budget.xlsx]Annual'!C10:C25)` read those values. The folder and letter case do not matter. A change to the values recalculates the formulas that read them. A link sheet is not a tab: `SHEETS`, 3-D references and the tab order do not include it. A reference to a link the store does not hold is still `#REF!`.
  
  A quoted reference with a drive in its path, such as `'C:\Reports\[Budget.xlsx]Annual'!C10`, is no longer read as a 3-D reference.

- [#430](https://github.com/chh-ay/sheetwrite/pull/430) [`8a75714`](https://github.com/chh-ay/sheetwrite/commit/8a7571407979f2c6b347335c949b8b0ad366b5cd) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas accept references to cells in other workbooks, in Excel's forms: `[Budget.xlsx]Annual!C10`, `SUM([Budget.xlsx]Annual!C10:C25)`, `'[Budget 2024.xlsx]Annual Plan'!C10` and `'C:\Reports\[Budget.xlsx]Annual'!C10` ([#226](https://github.com/chh-ay/sheetwrite/issues/226)). Before, the unquoted form was a syntax error, and a quoted form made the whole formula `#REF!`. The formula text now stays as written. A copy moves relative references, as in Excel. Row, column and sheet edits in this workbook do not change them. Without values for the other workbook, a reference shows `#REF!`; `IFERROR` and the other error functions handle it as an error value. A sheet of the same name in this workbook is never read in its place.

- [#788](https://github.com/chh-ay/sheetwrite/pull/788) [`abbd833`](https://github.com/chh-ay/sheetwrite/commit/abbd833c1b778fd542e498183c9cae15a80b61f0) Thanks [@chh-ay](https://github.com/chh-ay)! - Find takes Excel's wildcards and looks in formulas by default, as Excel's Find does.
  
  - `*` matches any run of characters, `?` one character, and `~` makes the next `*`, `?` or `~` literal. A search for a literal `*` or `?` now needs `~*` or `~?`.
  - A formula cell is searched by its formula text unless the new `SearchOptions.lookIn` is `"values"`. `grid.search("A1")` finds `=A1*2`, and a search that used to match a formula's result needs `lookIn: "values"`.
  - Replace rewrites formula text when looking in formulas, and replaces what a wildcard pattern matches. A replacement that would leave a formula the engine cannot read leaves that cell unchanged.
  - `SheetwriteStore.searchCells` and `searchCellsFlat` take the same `lookIn` option, and the engine's `search` takes a sixth argument, `formulas`.

- [#644](https://github.com/chh-ay/sheetwrite/pull/644) [`4c3de4c`](https://github.com/chh-ay/sheetwrite/commit/4c3de4c4d0b72742ea61d07465a7c1b24f23c316) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula help previews the result of a formula while you type. The engines add `previewFormula`, which evaluates a formula text in a cell without changing the store, and `@sheetwrite/core/functions` exports `previewFormula` for host editors. RAND, RANDBETWEEN and host functions are never run for a preview, and a preview that would read or build too much returns `cost-limit`. A range read is charged before its cells are scanned, so once a preview passes a limit no later range read scans any cells, even where `IFERROR` catches the refusal.

- [#301](https://github.com/chh-ay/sheetwrite/pull/301) [`08fbebf`](https://github.com/chh-ay/sheetwrite/commit/08fbebfd3b654070de6edbd15d4d72398eb5198d) Thanks [@chh-ay](https://github.com/chh-ay)! - Both engines export `formulaTokens(text)` and `checkFormulaSyntax(text)`. `formulaTokens` returns the tokens of formula text from the engine's own lexer as a `Uint32Array`, four numbers per token: the kind, the start and end as UTF-16 offsets, and 1 when whitespace comes before the token. It does not stop at an error: an open quote or bracket becomes one bad token to the end of the text. `checkFormulaSyntax` returns the first error of the engine's parser with its span, its message and an `incomplete` flag for a formula that ends too early, or `undefined`. Formula help in `@sheetwrite/core` uses them, so it marks exactly the formulas that the engine rejects. The parser's error messages are now sentences that a user can act on, such as "Add ) to close the (.".

- [#405](https://github.com/chh-ay/sheetwrite/pull/405) [`4727a3d`](https://github.com/chh-ay/sheetwrite/commit/4727a3de909c0645d11a0dc74196fecfea68008c) Thanks [@chh-ay](https://github.com/chh-ay)! - Compare two history versions ([#228](https://github.com/chh-ay/sheetwrite/issues/228)). `HistoryArchive.diffVersions({ from, to, cursor, maxEntries, signal, kernel })` from `@sheetwrite/core/history` returns one page of at most 1,000 changes: changed cells as typed columns (`HistoryDiffCells`: sheet, row, column, earlier position, `HistoryDiffFlag` bits and last writer), the before and after of each cell (`HistoryDiffDetail`), sheets added, removed or changed outside their cells (`HistoryDiffSheet`), changed workbook fields and a `cursor` for the next page. Sources and styles are compared by content, not calculated values. Rows and columns are aligned through the structural operations of the log, and each change names the last person whose write reached the cell. The comparison runs in a separate history-only WASM kernel, `@sheetwrite/wasm/history` (16.6 KB gzip, no formula engine), that loads on the first diff; the default and full engines do not change. `HistoryVersion.checkpoints` and `HistoryHead.checkpoints` list the checkpoints made since the previous marker, so the log between two retained versions stays readable.

- [#378](https://github.com/chh-ay/sheetwrite/pull/378) [`01b8d72`](https://github.com/chh-ay/sheetwrite/commit/01b8d729b92351e46e3f343aa08ca33604ef3284) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort cells in place, as Excel does. `store.sortRange(range, keys, { hasHeader })` moves the rows of a range in one undoable, synced transaction with the new `permuteRows` document operation and the new `"sort"` commit reason.
  
  - Values, formulas, cell styles, notes and one-row hyperlinks move with their row. Row heights, hidden rows, conditional formats, validation rules and protected ranges keep their addresses.
  - A formula in a moved row is adjusted for the move of its own row: relative row references without a sheet name move with the row; absolute rows and references with a sheet name stay. Formulas elsewhere keep their references and read the new values.
  - Hidden and filtered-out rows keep their place. Identically sized merged cells sort as whole records; other merged layouts reject the sort. A spill range that the sort would move only in part rejects the sort. A sort in a table must cover its whole body.
  - The operation carries the row order (one `u32` per row, base64), so every collaborator applies the same order. A concurrent edit inside the sorted range is a rebase conflict. Undo applies the inverse order and restores formulas whose adjusted references left the sheet.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Insert and Delete (Ctrl++ and Ctrl+-) can shift cells, as in Excel.
  
  - The dialog's Shift cells right and Shift cells down (left and up on delete) work, and it starts on them as Excel does: down (up) for a wide range, right (left) for a tall one.
  - The cells after the range in its columns (rows) move with their formats, notes, links, merged cells, validation and conditional-format rules. Formulas, defined names and charts that refer to them follow by Excel's rule for inserted and deleted cells: a range in those columns grows or shrinks, and a reference to a deleted cell becomes `#REF!`. One undo puts everything back.
  - An insert that would push cells that are not blank off the sheet does nothing and says so, and so does a shift that a table, PivotTable or merged cell is in the way of.
  - `grid.actions.insertCells` and `deleteCells` take `shift: "right" | "down"` to shift without the dialog. The `moveCells` operation takes `shift: true` for this; the engine's `moveCells`, `moveCellsLosses` and `moveFormulaCells` take a last `shift` argument.

- [#499](https://github.com/chh-ay/sheetwrite/pull/499) [`01b399c`](https://github.com/chh-ay/sheetwrite/commit/01b399ccf838032efe327e3dd63e301b7678ad11) Thanks [@chh-ay](https://github.com/chh-ay)! - Moving rows or columns (`moveRows`, `moveColumns`) moves the cells, as Excel's Cut and Insert Cut Cells does, and every reference in the workbook follows the cells it names. Before, a move ran as a delete and an insert: references to the moved cells became `#REF!`, and a moved formula read the cells that took its old place. A range loses a moved row or column at its edge and grows by a block that lands inside it, as in Excel, and undo restores the formulas that lost a row or column. A move that would split a table is refused, as in Excel.
  
  The engines add `CellStore.moveRows`, `CellStore.moveCols` and `CellStore.moveLosses`. `CellStore.moveNamedFormulaSource` is removed: the engine moves defined-name formulas itself.

- [#565](https://github.com/chh-ay/sheetwrite/pull/565) [`6525a47`](https://github.com/chh-ay/sheetwrite/commit/6525a470ab709feaa5973916e131782e8dad9e14) Thanks [@chh-ay](https://github.com/chh-ay)! - The pivot field list reads a field's distinct values from the engine in one call over the pivot's source rows, instead of reading the source column in windows. Dashboard pivot outputs and pivot source fields hand their buffers over instead of copying them. Results are unchanged.
  
  - `CellStore.distinctValuesInRows(sheet, col, startRow, endRow, limit)` returns the distinct values of one column over a range of data rows.
  
  Removed: `PivotOutput.kinds()`, `numbers()` and `texts()`; use `takeKinds()`, `takeNumbers()` and `takeTexts()` instead.
  Removed: `PivotFields.names()` and `types()`; use `takeNames()` and `takeTypes()` instead.

- [#393](https://github.com/chh-ay/sheetwrite/pull/393) [`b7cef92`](https://github.com/chh-ay/sheetwrite/commit/b7cef927b5223a57f2f5fd08d1a4b4749f0fa31a) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort commands rewrite the cells, as Excel does; the view sort stays as an option.
  
  - Sort A to Z and Sort Z to A (ribbon, compact ribbon, toolbar and the column context menu) and `grid.sortBy(col, ascending)` run Excel's quick sort: they sort the cells of the table body that holds the focus cell, or else the selected range, or else the current region around the focus cell. A first row of text over other values stays as a header. One undo restores the cells.
  - Data › Custom Sort opens the Sort panel: a range, "My data has headers", up to 64 sort levels, and "Sort view only".
  - Sort View A to Z and Sort View Z to A sort the displayed rows without moving cells.
  - New: `grid.sortRange(range, keys, { hasHeader })`, `grid.setViewSort(keys)`, `store.setViewSort(sheet, keys)`, the `sortView` and `customSort` grid actions, the `sortAscending`, `sortDescending`, `sortViewAscending` and `sortViewDescending` context-menu actions, and the `sortCustom` and `sortView` icons.
  
  Breaking changes:
  
  - Changed: `grid.sortBy(col, ascending)` now sorts the cells in place; for the display-only sort, use `grid.setViewSort([{ col, ascending }])` instead.
  - Removed: `store.sortBy(sheet, col, ascending)`; use `store.setViewSort(sheet, [{ col, ascending }])` instead.
  - Removed: `store.sortByMulti(sheet, keys)`; use `store.setViewSort(sheet, keys)` instead.
  - Removed: `grid.setSort(keys)`; use `grid.setViewSort(keys)` instead.
  - Removed: `grid.sortByMulti(keys)`; use `grid.setViewSort(keys)` instead.

- [#571](https://github.com/chh-ay/sheetwrite/pull/571) [`698c8ae`](https://github.com/chh-ay/sheetwrite/commit/698c8ae546cf11cf40fdf96ce222c1b788800794) Thanks [@chh-ay](https://github.com/chh-ay)! - Snapshot hydration, datasource pages and transaction writes pass a block's text cells to the engine as one UTF-8 buffer instead of one JavaScript string per cell. Results are unchanged.
  
  Removed: the `texts: string[]` argument of `CellStore.setSparseBlock`; pass `textBuf` and `textOffsets`, as `setBlockPacked` takes them, instead.

- [#306](https://github.com/chh-ay/sheetwrite/pull/306) [`e0c3655`](https://github.com/chh-ay/sheetwrite/commit/e0c3655b1fec3b8dd5771e234d8280a7bdf9cc4f) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUBTOTAL` and `AGGREGATE` skip hidden rows, as in Excel:
  
  - `SUBTOTAL` accepts codes 101 to 111. All codes skip the rows that a filter hides. Codes 101 to 111 also skip the rows that you hide (`hideRows`) and the rows of a collapsed row group. Before, codes 101 to 111 returned `#VALUE!`.
  - `SUBTOTAL` reads a cell argument, such as `A2` in `=SUBTOTAL(9,A2)`, as a reference: text in the cell is ignored, as in Excel, and the cell's row can be hidden.
  - `SUBTOTAL` skips cells whose formula calls `SUBTOTAL` or `AGGREGATE`, as `AGGREGATE` already did, so a subtotal is not counted two times.
  - `AGGREGATE` options 1, 3, 5 and 7 skip hidden rows. Before, they had no effect.
  - When you hide or show rows, collapse or expand a row group, or change a filter, only the `SUBTOTAL` and `AGGREGATE` formulas that read the sheet calculate again. Core sends the hidden rows of a sheet in one engine call per transaction.
  - New engine export `CellStore.setHiddenRows(sheet, manual, filtered)` sets the hidden rows of a sheet as packed `[first, last]` row ranges. A sheet without hidden rows uses no extra memory.

- [#641](https://github.com/chh-ay/sheetwrite/pull/641) [`0e7fcde`](https://github.com/chh-ay/sheetwrite/commit/0e7fcdeeb5fbd27e9f36b13d7448368b5bc2053b) Thanks [@chh-ay](https://github.com/chh-ay)! - Batch XLSX formula conversion now passes one joined string and cumulative UTF-16 ends into the engine and returns only the changed formulas. Unchanged strings stay in JavaScript, which removes the per-formula WASM string transfer cost on XLSX export ([#624](https://github.com/chh-ay/sheetwrite/issues/624)).
  
  Breaking for direct engine callers: `convertXlsxFormulas(sources, exporting)` becomes `convertXlsxFormulas(sources.join(""), ends, exporting, changedIndices)`. Each end is the sum of JavaScript string lengths through that source, so a surrogate pair counts as two units. `changedIndices` is a `Uint32Array` with at least one slot per source; the call returns only the changed formulas and writes their input positions to the front of `changedIndices`. Empty input passes `""` and empty arrays.
  
  Before:
  
  ```js
  const converted = engine.convertXlsxFormulas(sources, true);
  ```
  
  After:
  
  ```js
  let end = 0;
  const ends = Uint32Array.from(sources, (source) => (end += source.length));
  const changedIndices = new Uint32Array(sources.length);
  const changed = engine.convertXlsxFormulas(sources.join(""), ends, true, changedIndices);
  const converted = sources.slice();
  changed.forEach((formula, position) => { converted[changedIndices[position]] = formula; });
  ```
  
  The scalar `formulaToXlsx` and `formulaFromXlsx` exports are removed. Use the batch call with one source, `exporting` set to `true` or `false`, and keep the source when the result is empty. Core's `XlsxFormulaEngine.convert` keeps its array interface.

### Patch Changes

- [#574](https://github.com/chh-ay/sheetwrite/pull/574) [`9617540`](https://github.com/chh-ay/sheetwrite/commit/961754098df68b2eca3a04e3368beff7a63fbf72) Thanks [@chh-ay](https://github.com/chh-ay)! - Array formulas whose size comes from a cell, such as `=SEQUENCE(C1)`, now spill in every formula of a recalculation; the third and later ones no longer show `#NUM!`.

- [#666](https://github.com/chh-ay/sheetwrite/pull/666) [`4d3db35`](https://github.com/chh-ay/sheetwrite/commit/4d3db355df092c6843fbb33252a5b81e776ed276) Thanks [@chh-ay](https://github.com/chh-ay)! - Defining, changing or removing a defined name is faster in workbooks with many formulas: only the formulas that use the name, directly or through another name, are read again, instead of every formula of the workbook. The same holds when a row or column edit, a moved block, a removed sheet or a table edit changes a name.

- [#637](https://github.com/chh-ay/sheetwrite/pull/637) [`5dde259`](https://github.com/chh-ay/sheetwrite/commit/5dde259b3d674b471d8a5aae435f6ff84b9cee0d) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas use less memory: each node of a parsed formula is 24 bytes instead of 48 in WebAssembly, and references to other sheets are bound to the sheet while the formula is parsed. A formula that names a sheet that does not exist yet shows `#REF!` until that sheet is added or renamed to that name; then only the formulas that name it are updated, without parsing every formula again. References to other workbooks keep their exact text.

- [#648](https://github.com/chh-ay/sheetwrite/pull/648) [`8c22120`](https://github.com/chh-ay/sheetwrite/commit/8c22120da1f132be97be059eb99b536f1ba6c380) Thanks [@chh-ay](https://github.com/chh-ay)! - Editing a table is faster in workbooks with many formulas: table references are bound to the table while the formula is parsed, and the table's names are kept once, in the table, instead of in every formula. Adding, resizing, renaming or removing a table updates only the formulas that use it, without parsing every formula again, and appending rows leaves `[@Column]` formulas alone. A formula that names a table that does not exist yet shows `#NAME?` until that table is added, and keeps the text it was written with.

- [#603](https://github.com/chh-ay/sheetwrite/pull/603) [`e60813b`](https://github.com/chh-ay/sheetwrite/commit/e60813bde81fe58fe38afbe1098f4155a4356ea6) Thanks [@chh-ay](https://github.com/chh-ay)! - Text functions and the `&` operator read their text arguments in place instead of copying each one first, and `LEFT`, `RIGHT` and `MID` copy only the part they return. Formulas such as `=A1&" "&B1` or `=MID(A1,5,1)` recalculate about a quarter faster. Results do not change.

- [#639](https://github.com/chh-ay/sheetwrite/pull/639) [`70865bb`](https://github.com/chh-ay/sheetwrite/commit/70865bb498b9533c68ae8bec2f4fe090ee648ac7) Thanks [@chh-ay](https://github.com/chh-ay)! - Chart tracking no longer refreshes every formula-backed chart after unrelated value edits. While a chart tracker is attached, both engines report bounded rectangles of recomputed formulas and changed spill and pivot cells, and core names only charts whose sources intersect them. Overflow and custom stores keep the conservative refresh.

- [#318](https://github.com/chh-ay/sheetwrite/pull/318) [`3644d27`](https://github.com/chh-ay/sheetwrite/commit/3644d278220a06a4701bb53e9ad98efb5a108353) Thanks [@chh-ay](https://github.com/chh-ay)! - Remove redundant formula-transfer work, share criteria aggregation rules, and remove unused XLSX and declaration code. Correct engine safety and XLSX ownership comments without changing public behavior.

- [#562](https://github.com/chh-ay/sheetwrite/pull/562) [`af73fea`](https://github.com/chh-ay/sheetwrite/commit/af73fea9d637ff76cfc0ce6757d9098216011405) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUM`, `AVERAGE`, `COUNT` and `COUNTA` over a column of numbers read the column in one pass that keeps only what each needs, so they are faster on every machine; on Apple Silicon the previous column fold was slower than reading cell by cell. `MIN` and `MAX` keep their speed. Results do not change.

- [#702](https://github.com/chh-ay/sheetwrite/pull/702) [`045ded3`](https://github.com/chh-ay/sheetwrite/commit/045ded3ab9d4e288952a5eaf965b05457deb4337) Thanks [@chh-ay](https://github.com/chh-ay)! - Conditional-format formula rules evaluate their parsed formula in place at each visible cell instead of copying it for every cell. A window read no longer allocates for the formula at each cell. Results do not change.

- [#1194](https://github.com/chh-ay/sheetwrite/pull/1194) [`81a0897`](https://github.com/chh-ay/sheetwrite/commit/81a0897f43543250805f4510d509df04e145b178) Thanks [@chh-ay](https://github.com/chh-ay)! - A conditional-format formula whose references keep their columns fixed, such as `=SUM($A1:$C1)>12` or `=$C1>100`, is evaluated once per row of the visible window instead of once per cell. Such rules are the usual way to highlight whole rows.

- [#1328](https://github.com/chh-ay/sheetwrite/pull/1328) [`875dce2`](https://github.com/chh-ay/sheetwrite/commit/875dce2099345ff0fe62e1cb9ba99cf269d7a665) Thanks [@chh-ay](https://github.com/chh-ay)! - A "contains" filter that ignores case now matches non-ASCII letters in either case when more than one column filter applies, as in Excel: "É" finds both "École" and "école". Before, such a filter matched no row once a second filter was added.

- [#1324](https://github.com/chh-ay/sheetwrite/pull/1324) [`49c1391`](https://github.com/chh-ay/sheetwrite/commit/49c1391bd329e759f7d7e550fbb05d05a631bc1a) Thanks [@chh-ay](https://github.com/chh-ay)! - COUNTIF over a column that holds only numbers no longer counts a stored infinity under a criterion such as `">0"` or `"<0"`. Such a cell reads as `#NUM!`, as it already did for paged sheets and for COUNTIFS, SUMIF, AVERAGEIF, MAXIFS and MINIFS.

- [#517](https://github.com/chh-ay/sheetwrite/pull/517) [`a13996c`](https://github.com/chh-ay/sheetwrite/commit/a13996cdbdfc503da1105a7f43716e0817d5b1fa) Thanks [@chh-ay](https://github.com/chh-ay)! - `COUNTIF(S)`, `SUMIF(S)`, `AVERAGEIF(S)`, `MAXIFS` and `MINIFS` over single columns of typed-in values test each criterion down its whole column into a row mask, then read only the matched rows. Checking that a range holds only typed-in values, which these functions and `SUMPRODUCT`, `PERCENTILE.INC`, `CORREL` and `COVARIANCE` do first, reads the column in one pass without a branch per cell. No formula result changes.

- [#642](https://github.com/chh-ay/sheetwrite/pull/642) [`de829a5`](https://github.com/chh-ay/sheetwrite/commit/de829a5b93c79d197bd12262d610797fd518fb25) Thanks [@chh-ay](https://github.com/chh-ay)! - Criteria functions and `SUMPRODUCT` share the range view's borrowed literal columns. Criteria folds use one row-major reader for formula and paged cells, preserving error and loading order without materializing whole ranges.

- [#1313](https://github.com/chh-ay/sheetwrite/pull/1313) [`e710ee5`](https://github.com/chh-ay/sheetwrite/commit/e710ee566c1d960cff82634b7ab0d0ca27c2ffa7) Thanks [@chh-ay](https://github.com/chh-ay)! - Ctrl+Arrow on a sorted or filtered sheet stops at a formula whose result is blank, as it already did on an unsorted sheet and as Excel does. Before, the sorted and filtered views skipped such a formula as if the cell were empty.

- [#889](https://github.com/chh-ay/sheetwrite/pull/889) [`9144766`](https://github.com/chh-ay/sheetwrite/commit/9144766700cebc78f635b041c4136e81018cf367) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula that uses a defined name now holds the name's id instead of a copy of its formula. Defining, changing or removing a name, and row and column edits in workbooks with names, are about twice as fast, and workbooks with many name uses keep less memory. A name whose formula has relative references is read in place for each cell that uses it instead of in a copy.

- [#425](https://github.com/chh-ay/sheetwrite/pull/425) [`85f214a`](https://github.com/chh-ay/sheetwrite/commit/85f214a1e3b5467a3fede1516e273eb6dff396dd) Thanks [@chh-ay](https://github.com/chh-ay)! - Defined names that hold a formula are resolved once for every formula that uses them, not cached per using sheet. A name whose expansion depends on the using cell or sheet is still expanded where it is used. Name results do not change.

- [#385](https://github.com/chh-ay/sheetwrite/pull/385) [`0975f07`](https://github.com/chh-ay/sheetwrite/commit/0975f07912d62896d239adf449b3552944728c24) Thanks [@chh-ay](https://github.com/chh-ay)! - `COUNTIF` with a number criterion (`=COUNTIF(A1:A100000,">5")`) is now 11–18 times faster when its range holds only number values. It compares the stored numbers directly instead of reading each cell. Ranges with text, blanks, formulas or paged storage, and text or wildcard criteria, use the cell reader as before. No formula result changes.

- [#367](https://github.com/chh-ay/sheetwrite/pull/367) [`2270082`](https://github.com/chh-ay/sheetwrite/commit/2270082dd02bf5fc3f9e5452776991a54831bc27) Thanks [@chh-ay](https://github.com/chh-ay)! - Store formula entries in workbook-owned slots with stable numeric ids. Recalculation collects affected ids in a bitset and one flat worklist. Indexed pass state replaces the formula result map and visiting set. Row and column edits keep surviving formula ids, and memory transfers continue to use cell addresses.
  
  Vacant slots hold the free-list links without separate list allocations.
  
  Entry storage grows in small pages, so loading formulas does not repeatedly move the whole formula table.

- [#725](https://github.com/chh-ay/sheetwrite/pull/725) [`3138c97`](https://github.com/chh-ay/sheetwrite/commit/3138c979d68adde57754390dd5f5a0b4633e042f) Thanks [@chh-ay](https://github.com/chh-ay)! - The API reference describes the snapshot getters, the parameters and results of the formula functions, and the loaders' `source` parameter.

- [#972](https://github.com/chh-ay/sheetwrite/pull/972) [`8f3a85b`](https://github.com/chh-ay/sheetwrite/commit/8f3a85b42ef9696c57a7309d655d16cf31304510) Thanks [@chh-ay](https://github.com/chh-ay)! - Distinct-value reads over a column range run several times faster on a column of repeated text: `distinctValues`, AutoComplete's column read, the pivot field list and the AutoFilter dropdown's values and counts. Text that was met before is skipped or counted in one small loop over the column's stored kinds and string ids. The values, their order, counts and formats do not change.

- [#924](https://github.com/chh-ay/sheetwrite/pull/924) [`a435a3c`](https://github.com/chh-ay/sheetwrite/commit/a435a3c2f9a1e7ff031d19fbb7d0d189111be5e3) Thanks [@chh-ay](https://github.com/chh-ay)! - Distinct-value reads that only list values (`distinctValues`, AutoComplete, the pivot field list) mark text with one bit per string again and skip the counts and styles that only the AutoFilter dropdown reads.

- [#906](https://github.com/chh-ay/sheetwrite/pull/906) [`447e6b8`](https://github.com/chh-ay/sheetwrite/commit/447e6b821d539e6892fb8b8401d3fd02224b6d51) Thanks [@chh-ay](https://github.com/chh-ay)! - Distinct-value reads hand their texts to JavaScript as one string with each text's length, instead of one string per value, so JavaScript decodes them in one call. AutoComplete's first typed key, the AutoFilter dropdown of a text column and `grid.distinctValues` read many distinct texts faster. `DistinctColumn` gains `takeTextJoined()` and `takeTextLengths()`; `takeTexts()` is unchanged.

- [#339](https://github.com/chh-ay/sheetwrite/pull/339) [`663d875`](https://github.com/chh-ay/sheetwrite/commit/663d8758dc8a9a12da4b4424b2f028fa61ca4cd6) Thanks [@chh-ay](https://github.com/chh-ay)! - Engine builds now fail if an optimized WebAssembly function exceeds 75,000 bytes, below JavaScriptCore's 100,000-byte optimizing-compiler limit. Build output lists the ten largest functions by name and explains how to split an oversized evaluator. Function names are removed before packaging, so the published WebAssembly bytes do not change.

- [#1163](https://github.com/chh-ay/sheetwrite/pull/1163) [`92e3b6c`](https://github.com/chh-ay/sheetwrite/commit/92e3b6cf967b73b186f7285ad56cb705c1ef19cb) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine's JavaScript glue no longer carries the Rust documentation as comments. A page that loads the default engine downloads 12.8 KB less JavaScript (Brotli), and 13.7 KB less with the full engine. The types in `sheetwrite_wasm.d.ts` keep the documentation.

- [#457](https://github.com/chh-ay/sheetwrite/pull/457) [`c8f462a`](https://github.com/chh-ay/sheetwrite/commit/c8f462a7a867e3c0a5d728bae017462a97636fe3) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula rewrites that follow tab moves, row and column edits, sheet renames, table changes and sheet removal share one walk over a formula's child expressions, which lists every node kind (part of [#250](https://github.com/chh-ay/sheetwrite/issues/250)). A new kind of formula node can no longer be skipped silently by a catch-all arm.

- [#335](https://github.com/chh-ay/sheetwrite/pull/335) [`2c386ac`](https://github.com/chh-ay/sheetwrite/commit/2c386ac3af54cee76c983ee5c4dee4d80a822e17) Thanks [@chh-ay](https://github.com/chh-ay)! - Every function reads number text and wildcard patterns with one rule (part of [#250](https://github.com/chh-ay/sheetwrite/issues/250)):
  
  - Arithmetic and number arguments read text the way `VALUE` does: `="1,000"+0` is 1000, `="50%"*2` is 1 and `="2024-01-31"+0` is 45322. Before, they gave `#VALUE!`. Excel converts text "in a format that would usually be accepted for a number" wherever an operator expects one, and reads date text the same way (`="6/1/2001"-"5/1/2001"` is 31): see Microsoft's [Calculation operators and precedence in Excel](https://support.microsoft.com/en-us/excel/calculation-operators-and-precedence-in-excel), "How Excel converts values in formulas".
  - Date text must be the whole text, or a date followed by a time: `="2024-01-31 12:00"+0` is 45322.5 and `=VALUE("2024-01-31T06:00")` is 45322.25, but `="2024-01-31 notes"+0`, `=VALUE("2024-01-31 notes")` and `=DAY("2024-01-31 notes")` are `#VALUE!`. Before, `VALUE` and date arguments read the date and ignored the rest of the text.
  - A space inside a number is text, as in Excel: `=VALUE("1 234")` is `#VALUE!`; before, it was 1234. `NUMBERVALUE` still ignores spaces, as documented.
  - A criterion of `inf` or `nan` is text, as in Excel: `=COUNTIF(A1,"inf")` counts a cell with the text `inf`. Before, it compared with an infinite number and counted nothing.
  - In criteria (`COUNTIF`, `SUMIFS`, the database functions) and wildcard lookups (`XLOOKUP` and `XMATCH` match mode 2), `?` matches one character as written, and case folds one character at a time, as in `SEARCH`: `=COUNTIF(A1,"?")` counts `İ`, and `=XMATCH("CAFÉ",A1:A9,2)` finds `café`.

- [#452](https://github.com/chh-ay/sheetwrite/pull/452) [`bebc860`](https://github.com/chh-ay/sheetwrite/commit/bebc860402ca104fa8ebe1c657c41f6af529d371) Thanks [@chh-ay](https://github.com/chh-ay)! - One owner in the engine for each rule that several places copied (part of [#250](https://github.com/chh-ay/sheetwrite/issues/250)): column letters (`ADDRESS`, `INDIRECT` R1C1 text and formula text), transferred error slots, and the walk over a formula's child expressions for the checks that only read a formula (volatile functions, LET, spill references, 3-D references). That walk lists every node kind, so a new kind cannot be skipped by a catch-all. Analysis functions follow one depth rule: a context holds the depth of its call, and arguments evaluate one level deeper.

- [#1182](https://github.com/chh-ay/sheetwrite/pull/1182) [`c417b67`](https://github.com/chh-ay/sheetwrite/commit/c417b67d4022902e9296378930bd8411ec8964f9) Thanks [@chh-ay](https://github.com/chh-ay)! - The engines are smaller: `WORKDAY`, `NETWORKDAYS`, `MODE.SNGL`, `TRIMMEAN` and the full engine's function-name list sort through the engine's shared sorts instead of compiling their own. The default engine's WASM is 1.7 KB smaller and the full engine's 3.3 KB (Brotli). Results don't change.

- [#439](https://github.com/chh-ay/sheetwrite/pull/439) [`2493222`](https://github.com/chh-ay/sheetwrite/commit/2493222a57c88440c474988c15496329423a29d1) Thanks [@chh-ay](https://github.com/chh-ay)! - Engine memory transfer rejects malformed data with an error instead of aborting the engine or panicking later. An array longer than engine memory can hold is an error, not an allocation abort. A range transfer checks its cell kinds, that each string names its own string pool, and that each formula lies inside the range. A store transfer checks that the tab order lists each live sheet once and that sheet lookups, defined names, named ranges, tables and formula read sets name transferred sheets.

- [#329](https://github.com/chh-ay/sheetwrite/pull/329) [`48c8639`](https://github.com/chh-ay/sheetwrite/commit/48c86395551d8fe8db453e65c55b775c6c6d1a31) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula evaluator now keeps most function families (references, conditionals, information, volatile, criteria, lookup, math, statistics, financial) in their own out-of-line handlers; text and date stay inline because moving them out slowed text formulas. Before, wasm-opt folded the evaluator's single-caller helpers into `CellStore::eval_ast`, which grew to 99,911 bytes in the default engine. JavaScriptCore (Bun, Safari) never compiles a WebAssembly function of 100,000 bytes or more with its optimizing tier, so one more small change would have slowed every formula. No formula result changes.

- [#1114](https://github.com/chh-ay/sheetwrite/pull/1114) [`05817a8`](https://github.com/chh-ay/sheetwrite/commit/05817a809a71232ced574b099963d33cb87a75ea) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas load faster: the engine reads tokens, cell references and whole numbers in formula text with fewer steps. Loading 100,000 formulas takes about 7% less time.

- [#1179](https://github.com/chh-ay/sheetwrite/pull/1179) [`98a28e6`](https://github.com/chh-ay/sheetwrite/commit/98a28e62d49d5128fe2e6302e5d71d51b77211a7) Thanks [@chh-ay](https://github.com/chh-ay)! - Combined column filters are faster. Each filter now reads its own column down the rows the earlier filters kept, literal cells of a dense column are answered from their stored kind and value, and a value list matches literal text by its pool id. On 1,000,000 rows, a contains filter combined with another takes about 24% less time.

- [#1184](https://github.com/chh-ay/sheetwrite/pull/1184) [`b7e20c5`](https://github.com/chh-ay/sheetwrite/commit/b7e20c551bdaa5df1aa54eb5052b7d8022240f26) Thanks [@chh-ay](https://github.com/chh-ay)! - A contains filter is faster: the engine collects the rows it keeps 64 at a time through a bit mask instead of deciding each push separately. On 1,000,000 rows it takes about 19% less time.

- [#389](https://github.com/chh-ay/sheetwrite/pull/389) [`f25e99a`](https://github.com/chh-ay/sheetwrite/commit/f25e99a640d4291e44c12524c3674d40f647a760) Thanks [@chh-ay](https://github.com/chh-ay)! - Store formula dependency edges in flat arrays with numeric formula ids instead of hash maps of cell lists. Exact readers are kept per source column in row bands, range readers in one array, and the depth and cycle checks use indexed state. Dependency memory is smaller, and small formula edits patch the index in place.

- [#484](https://github.com/chh-ay/sheetwrite/pull/484) [`6bf7d02`](https://github.com/chh-ay/sheetwrite/commit/6bf7d0212f2abea022e63846730722b867abc186) Thanks [@chh-ay](https://github.com/chh-ay)! - Cells waiting for the next recalculation are kept in a flat sorted list instead of a hash set. Formulas made only of values, cell references and operators (`=A1+1`) skip the four metadata walks over their parsed tree that other formulas still need. Loading and editing such formulas, and small edits that start a recalculation, do less work. No formula result changes.

- [#307](https://github.com/chh-ay/sheetwrite/pull/307) [`5620780`](https://github.com/chh-ay/sheetwrite/commit/56207806761765cf486187dd1e72851813f75457) Thanks [@chh-ay](https://github.com/chh-ay)! - Paste, fill and conditional-format rules now rewrite formula references with the engine's own rules (part of [#246](https://github.com/chh-ay/sheetwrite/issues/246)). `=SUM(A:A)` pasted one column right becomes `=SUM(B:B)`, and a name such as `XYZ1`, past the last column, stays a name instead of becoming `#REF!`. A row or column insert, delete or move rewrites whole columns and rows in conditional-format formulas too. Only the references that change are rewritten, so the rest of the formula keeps its spacing and case.
  
  The engines export `translateFormula`, `shiftFormulaAxis` and `moveFormulaAxis`. `shiftA1Refs` from `@sheetwrite/core` now calls the engine, so it needs `initSheetwrite()` first. `rebaseDocumentOperations` needs it too when it moves a conditional format that has a formula.

- [#300](https://github.com/chh-ay/sheetwrite/pull/300) [`cfc6d1f`](https://github.com/chh-ay/sheetwrite/commit/cfc6d1fae12c8e3fd6b68db0b93af83a1ccb531e) Thanks [@chh-ay](https://github.com/chh-ay)! - More functions give the Excel result:
  
  - `ROUND`, `ROUNDUP`, `ROUNDDOWN`, `FIXED` and `DOLLAR` round the decimal value that Excel shows: `=ROUND(1.005,2)` is 1.01.
  - A number becomes text with 15 significant digits, as in Excel: `=(0.1+0.2)&""` is `0.3`.
  - `TEXT` applies number format codes: percent, thousands separators, digit placeholders, scientific notation, quoted text and sections (`=TEXT(0.5,"0%")` is `50%`).
  - `CHOOSE`, `INDEX`, `ADDRESS` and other position arguments ignore a fraction: `=CHOOSE(1.5,"a","b")` is `a`. `INDEX` with a zero row or column returns the whole column or row.
  - `ADDRESS`, `MATCH`, `XMATCH` and `XLOOKUP` return an error from an argument instead of `#VALUE!`.
  - `COUNTIF(range,"<>")` and other not-equal criteria count values of another type.
  - `SUMIF` and `AVERAGEIF` read as many sum cells as the criteria range has, from the top-left sum cell.
  - `YEAR(0)`, `MONTH(0)` and `DAY(0)` are 1900, 1 and 0. `DATE` before serial 0 and date parts of a negative serial are `#NUM!`.
  - `FLOOR` and `CEILING` need two arguments, give `#NUM!` for a positive number with a negative significance, and `FLOOR(0.3,0.1)` is 0.3. `CEILING(x,0)` is 0.
  - `REPLACE` with a start past the end appends the new text. `TRIM` removes only spaces, as in Excel.
  - In the full engine, an error argument of a `LAMBDA` reaches its body, so `=LAMBDA(x,IFERROR(x,0))(1/0)` is 0.

- [#387](https://github.com/chh-ay/sheetwrite/pull/387) [`bbd90b0`](https://github.com/chh-ay/sheetwrite/commit/bbd90b0ab1c7f401ec2d0b2d63b0b6250b74b1f7) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading formulas in address order appends to the formula index without a search, and reads the stored entry by its id. Dense columns and large workbooks reserve whole index and slot pages, so loading copies less.

- [#1343](https://github.com/chh-ay/sheetwrite/pull/1343) [`8344541`](https://github.com/chh-ay/sheetwrite/commit/8344541bb6bb8ac728a849d10e69f9d11a1c72a5) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula whose result is an empty cell, such as `=C1` when C1 is empty, an `INDEX` or lookup that finds an empty cell, or a spilled element over one, now holds the number 0, as in Excel. The grid shows 0, `COUNT` counts the cell, `ISBLANK` and `COUNTBLANK` no longer treat it as empty, and filters, sorting, Find, charts and the XLSX export read 0. `=""` still shows nothing, and functions that take the empty cell itself, such as `ISBLANK(C1)` and `SUM(C1)`, still see it as blank. Before, such a formula showed nothing.

- [#300](https://github.com/chh-ay/sheetwrite/pull/300) [`cfc6d1f`](https://github.com/chh-ay/sheetwrite/commit/cfc6d1fae12c8e3fd6b68db0b93af83a1ccb531e) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas accept more Excel syntax:
  
  - Numbers with an exponent, such as `=1E3` and `=SUM(1.5E-3)`.
  - Whole columns and rows, such as `=SUM(A:A)`, `=SUM($A:$C)` and `=SUM(Sheet2!1:1)`. They read only the rows and columns that the sheet has, keep their column or row through row and column edits and copies, and are written back in this short form. `ROWS(A:A)` is 1048576.
  - A name such as `XYZ1` that is past column XFD or row 1048576 is a name, not a cell.
  - A row or column edit keeps the text of a formula whose references it does not move, so `=A1+B1*2` stays as written.

- [#497](https://github.com/chh-ay/sheetwrite/pull/497) [`c9fc2a8`](https://github.com/chh-ay/sheetwrite/commit/c9fc2a81017afcdb958f5748ac71789a255ad5c2) Thanks [@chh-ay](https://github.com/chh-ay)! - A sheet rename, a sheet delete, a row or column insert or delete, a tab move and a table change keep the formula text as the user wrote it, as Excel does: only the references change. Before, the engine wrote the whole formula again with parentheses around every operator, so `=Sales!A1+1` became `=('Sales Data'!A1+1)`. The same holds for defined-name formulas. The engine writes the new references when the text is read, so a rename over 100,000 formulas takes 116 ms instead of 189 ms, and a row insert 24 ms instead of 88 ms.

- [#888](https://github.com/chh-ay/sheetwrite/pull/888) [`202525e`](https://github.com/chh-ay/sheetwrite/commit/202525e5609ff968522c4171a874cce1ca76f067) Thanks [@chh-ay](https://github.com/chh-ay)! - Fraction and Text number formats work as in Excel.
  
  - Fraction codes such as `# ?/?`, `# ??/??`, `# ???/???`, `# ?/4`, `# ??/16` and `# ??/100` show the closest fraction (or the fixed number of parts) in cells and in `TEXT()`: `5.25` with `# ?/?` shows `5 1/4`. They used to show a rounded whole number in cells and stray digits in `TEXT()`.
  - The Text format `@` shows a number as General would; a cell used to show nothing. What you type into a cell formatted as Text stays text exactly as typed, so `0123` keeps its zero and `=A1` is not a formula.
  - An entry typed into a cell keeps the cell's formatting, as in Excel, with Enter, Tab and Ctrl+Enter alike. It used to clear the cell's style, bold and number format included.
  - Format Cells has the Fraction and Text categories, and the Home number format list has Fraction and Text.
  - `parseCellInput` takes the cell's effective number format as an optional third argument, so a formula bar keeps Text cells' input as text too.

- [#1324](https://github.com/chh-ay/sheetwrite/pull/1324) [`49c1391`](https://github.com/chh-ay/sheetwrite/commit/49c1391bd329e759f7d7e550fbb05d05a631bc1a) Thanks [@chh-ay](https://github.com/chh-ay)! - Functions take up to 255 arguments, as in Excel: `SUM`, `AVERAGE`, `NPV`, `SUBTOTAL`, `IMSUM` and the others no longer show `#VALUE!` at 255. A call with 256 or more arguments is a syntax error ("A function takes at most 255 arguments."), as Excel refuses such a formula; before, `VSTACK` and other functions accepted it.

- [#1146](https://github.com/chh-ay/sheetwrite/pull/1146) [`c5c658e`](https://github.com/chh-ay/sheetwrite/commit/c5c658edeef94428b0ea501ab9e3ca7aba347076) Thanks [@chh-ay](https://github.com/chh-ay)! - A function that takes one value runs once for each element when it gets an array or a range, as in Excel, and spills an array of the same shape. `=LEN(A1:A3)` spills three lengths and `=ROUND(IF(A1:A3>1,A1:A3,0),0)` three rounded values. Before, both showed only the first result.
  
  - Covered: the math, trigonometry, text, date, logical and IS functions, PV, FV, PMT, IPMT, PPMT, RATE and RANDBETWEEN, the criteria of COUNTIF, SUMIF and AVERAGEIF, `k` of LARGE, SMALL, PERCENTILE.INC and QUARTILE.INC, and the lookup value of LOOKUP, MATCH, XMATCH, VLOOKUP and HLOOKUP.
  - Arguments that take a range are not expanded: `=SUM(A1:A3)` and `=COUNTIF(A1:A3,">1")` still give one result.
  - The arguments broadcast as operators do: a single row or column repeats, and an array smaller than the result gives `#N/A` outside itself. An error stays in its own cell.
  - Functions over such a call see every element: `=SUM(ABS({-1,2}))` gives 3. Before, it gave 1.

- [#1314](https://github.com/chh-ay/sheetwrite/pull/1314) [`23f7b56`](https://github.com/chh-ay/sheetwrite/commit/23f7b56beecf1b2f16231c19bd36c5985fc4124d) Thanks [@chh-ay](https://github.com/chh-ay)! - Joining a whole number to text (`"A"&12`) and other text that shows a whole number in General form is faster. The text is unchanged.

- [#1184](https://github.com/chh-ay/sheetwrite/pull/1184) [`b7e20c5`](https://github.com/chh-ay/sheetwrite/commit/b7e20c551bdaa5df1aa54eb5052b7d8022240f26) Thanks [@chh-ay](https://github.com/chh-ay)! - Changing a filter on a large sheet is faster. The view now hands the engine the rows the filter keeps, which it already has, and the engine lists the rows the filter hides for SUBTOTAL and AGGREGATE itself, instead of JavaScript listing them first.

- [#1325](https://github.com/chh-ay/sheetwrite/pull/1325) [`2f458d1`](https://github.com/chh-ay/sheetwrite/commit/2f458d192c12fff75973305d89797d8a0515efbc) Thanks [@chh-ay](https://github.com/chh-ay)! - Filters are faster in workbooks without SUBTOTAL or AGGREGATE. A filter or hidden row used to send the rows it hides to the engine on every change, for formulas that skip hidden rows. The store now keeps them until a formula that may read them is entered, and sends the latest rows then. On 10,000 rows a column filter takes about 10% less time.

- [#1267](https://github.com/chh-ay/sheetwrite/pull/1267) [`7a73a9a`](https://github.com/chh-ay/sheetwrite/commit/7a73a9a49871a99d9b3aac1c84153f30c42bedba) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history skips a compare request whose piece lies outside the loaded cells, instead of stopping on an out-of-range read.

- [#607](https://github.com/chh-ay/sheetwrite/pull/607) [`6f20ac0`](https://github.com/chh-ay/sheetwrite/commit/6f20ac05643466e166490000661d1fcb27ec136b) Thanks [@chh-ay](https://github.com/chh-ay)! - Comparing two versions in version history is faster. The diff kernel finds the last writer of the changed cells in one pass over the write log for each window it compares, instead of one pass per changed cell, and hands each page column to JavaScript without copying it. Pages, their order and the cells they show are unchanged.

- [#1229](https://github.com/chh-ay/sheetwrite/pull/1229) [`37db276`](https://github.com/chh-ay/sheetwrite/commit/37db27685b07ee12cac364e921bb38fa03124a8b) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history no longer moves who-wrote-which-cell for a row or column insert, remove or move that it ignores, and a move of zero rows or columns at the start no longer stops the diff.

- [#1267](https://github.com/chh-ay/sheetwrite/pull/1267) [`7a73a9a`](https://github.com/chh-ay/sheetwrite/commit/7a73a9a49871a99d9b3aac1c84153f30c42bedba) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history ignores a row or column insert that would make a sheet longer than its row or column limit can count, instead of stopping on an overflow.

- [#1267](https://github.com/chh-ay/sheetwrite/pull/1267) [`7a73a9a`](https://github.com/chh-ay/sheetwrite/commit/7a73a9a49871a99d9b3aac1c84153f30c42bedba) Thanks [@chh-ay](https://github.com/chh-ay)! - Version history no longer stops on an overflow when rows or columns are inserted before a write whose range reaches the last row or column number.

- [#1104](https://github.com/chh-ay/sheetwrite/pull/1104) [`1e8ba7d`](https://github.com/chh-ay/sheetwrite/commit/1e8ba7d8701029cb4999de1598a60133ee9be54c) Thanks [@chh-ay](https://github.com/chh-ay)! - `IF` without a `value_if_false` argument now returns `FALSE` when the condition is false, as in Excel: `=IF(1>2,"yes")` shows `FALSE`, not `0`. An empty branch, as in `=IF(TRUE,)` or `=IF(FALSE,1,)`, now shows `0` instead of an empty cell.

- [#1143](https://github.com/chh-ay/sheetwrite/pull/1143) [`35db776`](https://github.com/chh-ay/sheetwrite/commit/35db776a0f4846d84e6383aafe4fd5e217bab41a) Thanks [@chh-ay](https://github.com/chh-ay)! - IF takes an array or a range as its condition, as in Excel. `=IF(A1:A3>1,"big","small")` spills one result for each cell, and `=SUM(IF(A1:A3>1,B1:B3))` adds the values whose condition is TRUE. Before, both gave `#VALUE!`.
  
  - The condition and both branches broadcast to one shape. A single value, row or column repeats; an array with fewer rows or columns than the result, and more than one, gives `#N/A` in the cells outside it. A missing `value_if_false` gives FALSE and an empty branch gives 0 in each cell. An error in the condition stays in its own cell.
  - IFERROR, IFNA, IFS, SWITCH and CHOOSE take arrays the same way: `=IFERROR(A1:A3/B1:B3,0)`, `=SWITCH(A1:A3,1,"one","other")` and `=CHOOSE({1,2},B1:B3,A1:A3)` spill one result for each element.
  - A branch can be a range or an array: `=IF(A1>0,A1:A3,0)` spills the range when A1 is positive. A scalar condition still evaluates only the branch it takes.
  - FILTER, SORT and the other array functions take such an IF: `=SORT(IF(A1>0,A1:A3,B1:B3))` sorts the range IF returns.
  - An empty fallback in IFERROR or IFNA gives 0, as in Excel: `=IFERROR(1/0,)` shows 0. Before, the cell was empty.

- [#594](https://github.com/chh-ay/sheetwrite/pull/594) [`7c3e738`](https://github.com/chh-ay/sheetwrite/commit/7c3e738bda70c72c344514bc33ec2d6fb93e720f) Thanks [@chh-ay](https://github.com/chh-ay)! - Read scalar INDEX results directly from their ranges without constructing a full value matrix. On paged sheets, INDEX now waits only for its selected cell and position arguments, not for unrelated unloaded cells in the area. Its text budget applies only to the selected result, so a short result is no longer rejected because unrelated text exceeds the array-copy budget. The whole-area shape limit remains unchanged. Materialized ranges read in column order through the same range view and retain their text-copy budget.

- [#1314](https://github.com/chh-ay/sheetwrite/pull/1314) [`23f7b56`](https://github.com/chh-ay/sheetwrite/commit/23f7b56beecf1b2f16231c19bd36c5985fc4124d) Thanks [@chh-ay](https://github.com/chh-ay)! - INDIRECT with a plain cell address such as `"A12"` finds the cell without parsing the text as a formula, so INDIRECT formulas recalculate about 20% faster.

- [#1184](https://github.com/chh-ay/sheetwrite/pull/1184) [`b7e20c5`](https://github.com/chh-ay/sheetwrite/commit/b7e20c551bdaa5df1aa54eb5052b7d8022240f26) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading columnar data is faster. After a load in which every text is still in use, the string pool keeps its ids and only releases spare capacity, instead of storing every text again and rewriting every cell; a sheet without text skips the step. A block without formulas or text no longer allocates scratch arrays for them.

- [#721](https://github.com/chh-ay/sheetwrite/pull/721) [`c9c24cb`](https://github.com/chh-ay/sheetwrite/commit/c9c24cbca3c8cd6c9cf82787b2abfeebe624f8ca) Thanks [@chh-ay](https://github.com/chh-ay)! - `InitOutput` is described as the raw module output the loader uses, not API to call.

- [#1314](https://github.com/chh-ay/sheetwrite/pull/1314) [`23f7b56`](https://github.com/chh-ay/sheetwrite/commit/23f7b56beecf1b2f16231c19bd36c5985fc4124d) Thanks [@chh-ay](https://github.com/chh-ay)! - IRR reads its cash flows once per call instead of on every step of its solver, so IRR formulas recalculate faster. Results are unchanged.

- [#1325](https://github.com/chh-ay/sheetwrite/pull/1325) [`2f458d1`](https://github.com/chh-ay/sheetwrite/commit/2f458d192c12fff75973305d89797d8a0515efbc) Thanks [@chh-ay](https://github.com/chh-ay)! - SUBTOTAL and AGGREGATE inside a LAMBDA skip hidden rows, as in Excel. A range passed to a LAMBDA, such as `=Total(B1:B6)` with `Total` defined as `=LAMBDA(r,SUBTOTAL(9,r))`, is read as that range, so the rows a filter or the user hides are left out.

- [#1314](https://github.com/chh-ay/sheetwrite/pull/1314) [`23f7b56`](https://github.com/chh-ay/sheetwrite/commit/23f7b56beecf1b2f16231c19bd36c5985fc4124d) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading a column of formulas of one shape is faster: each formula is compared with the shape the formula before it matched before any other work.

- [#540](https://github.com/chh-ay/sheetwrite/pull/540) [`8ab14dc`](https://github.com/chh-ay/sheetwrite/commit/8ab14dc16bf0d86550b38cda302f0687866aa149) Thanks [@chh-ay](https://github.com/chh-ay)! - LET bindings that are function calls with a single-value result, such as `SUM`, `ROUND` or `XLOOKUP`, now also read from slots resolved when the formula is entered, instead of being copied into every use on every recalculation. Calls that can return a reference or an array (`INDEX`, `CHOOSE`, `OFFSET`, `INDIRECT`, the array functions) keep the previous path; results do not change.

- [#537](https://github.com/chh-ay/sheetwrite/pull/537) [`d41651f`](https://github.com/chh-ay/sheetwrite/commit/d41651fc4865a1602c84b1f635c0df6a16ace46b) Thanks [@chh-ay](https://github.com/chh-ay)! - A LET whose bindings are plain calculations (constants, operators, cells and other bindings) reads its bindings from slots resolved when the formula is entered, instead of copying each binding's expression into every use on every recalculation. Such a LET recalculates with about a quarter of the work and no heap allocation per formula; formulas, written text and results do not change.

- [#1313](https://github.com/chh-ay/sheetwrite/pull/1313) [`e710ee5`](https://github.com/chh-ay/sheetwrite/commit/e710ee566c1d960cff82634b7ab0d0ca27c2ffa7) Thanks [@chh-ay](https://github.com/chh-ay)! - Changing a defined name no longer binds again and recalculates the formulas that use another name whose LET has a variable of the same spelling. Inside its LET, such a variable reads its own value, as in Excel, so those formulas do not depend on the changed name.

- [#449](https://github.com/chh-ay/sheetwrite/pull/449) [`45a0b1f`](https://github.com/chh-ay/sheetwrite/commit/45a0b1f2977df891203bf7685f6e81ee852c2820) Thanks [@chh-ay](https://github.com/chh-ay)! - `COUNTIF`, `COUNTIFS`, `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` are now 4–8 times faster over ranges of typed-in values, such as `=SUMIFS(D1:D100000,A1:A100000,">=50000",C1:C100000,"keep")`. They read each cell's stored number, text or logical value in place instead of building a value, and a text copy, for every cell. Ranges with formulas, spilled values or paged storage use the cell reader as before. No formula result changes.

- [#454](https://github.com/chh-ay/sheetwrite/pull/454) [`85367f4`](https://github.com/chh-ay/sheetwrite/commit/85367f46bbbfe784732f4dcad5cb5cc2385118b1) Thanks [@chh-ay](https://github.com/chh-ay)! - `PERCENTILE.INC` with a number as its fraction (`=PERCENTILE.INC(A1:A100000,0.9)`), `CORREL`, `COVARIANCE.S` and `COVARIANCE.P` read ranges of typed-in values in place instead of copying them into lists first. Ranges with formulas, spilled values or paged storage, and computed fractions, use the existing path. No formula result changes.

- [#453](https://github.com/chh-ay/sheetwrite/pull/453) [`725732b`](https://github.com/chh-ay/sheetwrite/commit/725732bbd8767ba6abd1e862a4af88a1acf01228) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUMPRODUCT` over ranges of typed-in values, such as `=SUMPRODUCT(A1:A100000,B1:B100000)`, is now about 4 times faster and no longer copies its ranges into lists first (about 10 MB less temporary memory for two 100,000-row ranges). Ranges with formulas, spilled values or paged storage, and computed arguments, use the existing path. No formula result changes.

- [#719](https://github.com/chh-ay/sheetwrite/pull/719) [`3f52cfc`](https://github.com/chh-ay/sheetwrite/commit/3f52cfc5a3eea8ab2d9bee8a9e9d27f09997b25c) Thanks [@chh-ay](https://github.com/chh-ay)! - A dense sheet that would pass the workbook's dense-cell limit now continues in local pages instead of refusing the edit: the engine moves its cells into pages that are never evicted and always loaded, and the sheet still behaves as a dense sheet. A snapshot that places sheets past `maxDenseCells` loads them the same way. Local sheets share a new workbook-wide limit, `maxLocalPagedCells` (20,000,000 cells by default); an insert past it is rejected with a `local-paged-cells` resource-limit issue, which replaces `dense-cells`. The store gives `maxDenseCells` and `maxLocalPagedCells` to the engine, capped at its ceilings of 5,000,000 and 20,000,000, so core and engine place and refuse sheets the same way. With the default limits an untrusted dense-storage snapshot can now make the engine hold up to 25,000,000 cells instead of 5,000,000; `maxLocalPagedCells: 0` keeps the old ceiling. Releasing engine memory now also returns paged pages that evictions, row deletes or a shrinking local sheet left free.

- [#520](https://github.com/chh-ay/sheetwrite/pull/520) [`cf90c45`](https://github.com/chh-ay/sheetwrite/commit/cf90c45b95e123ea984e06d3361981e76668b9a2) Thanks [@chh-ay](https://github.com/chh-ay)! - An exact `XLOOKUP`, `XMATCH`, `MATCH`, `VLOOKUP` or `HLOOKUP` for a number in a range of typed-in values compares the stored numbers directly instead of building a value per cell. Checking that a lookup range holds only typed-in values reads each column in one pass and counts text sizes only when the column holds text. No formula result changes.

- [#428](https://github.com/chh-ay/sheetwrite/pull/428) [`2625510`](https://github.com/chh-ay/sheetwrite/commit/26255105d445edb7e862ba738654e4cad0b4202d) Thanks [@chh-ay](https://github.com/chh-ay)! - `MATCH`, `XMATCH`, `VLOOKUP`, `HLOOKUP` and `XLOOKUP` search ranges of plain values where they are stored instead of copying them into decoded tables. Formulas that search the same range in one recalculation share one sorted position index, which also covers key columns that mix numbers, text and logical values. The lookup table, list, result, sortedness, type and bucket caches are removed. Results are unchanged.

- [#1113](https://github.com/chh-ay/sheetwrite/pull/1113) [`62aa7f7`](https://github.com/chh-ay/sheetwrite/commit/62aa7f75d802012243bfb1f5a3bf3dc320a8e3a4) Thanks [@chh-ay](https://github.com/chh-ay)! - Defining a chain of names over a name that one sheet redefines, and entering a formula that uses the chain, no longer take time that doubles with each link. A workbook could freeze a tab this way.

- [#431](https://github.com/chh-ay/sheetwrite/pull/431) [`143a647`](https://github.com/chh-ay/sheetwrite/commit/143a647c610af9955e719f8be818a9609ed6d1d9) Thanks [@chh-ay](https://github.com/chh-ay)! - Fix a hang when a chain of defined names uses each next name more than once. Each name is expanded once per formula again, and definitions are resolved in dependency order.

- [#1312](https://github.com/chh-ay/sheetwrite/pull/1312) [`023142b`](https://github.com/chh-ay/sheetwrite/commit/023142b569c73ca428b7938b89454356a1b8ac48) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting a view by several keys is faster when a key holds text, logical values or blanks but no number: those keys sort on 64-bit keys instead of 128-bit ones. On 100,000 and 1,000,000 rows a three-key sort takes about 23% less time.

- [#969](https://github.com/chh-ay/sheetwrite/pull/969) [`20d59af`](https://github.com/chh-ay/sheetwrite/commit/20d59af852c8ca82e48c8c80c46e5ba2922b6d60) Thanks [@chh-ay](https://github.com/chh-ay)! - In Node, `initSheetwrite()` and `createEngine()` read the bundled engine file synchronously. The asynchronous read waited on Node's thread pool four times (open, size, read, close) before the engine could compile, which made a cold start about 2 ms slower in the median and up to 20 ms slower in its slowest runs on a busy core.

- [#473](https://github.com/chh-ay/sheetwrite/pull/473) [`1d0cf59`](https://github.com/chh-ay/sheetwrite/commit/1d0cf59764de8ab436a9f9506fad52694cba6d76) Thanks [@chh-ay](https://github.com/chh-ay)! - Search and filter skip writing a number cell out as text when the search text has a character no number's text contains, such as a letter, so searching numeric columns for text is several times faster. Numbers with many significant digits are also written as text faster in formula text, search and filter. Results and matches are unchanged.

- [#436](https://github.com/chh-ay/sheetwrite/pull/436) [`872c448`](https://github.com/chh-ay/sheetwrite/commit/872c448a05577d8b0ed7e00bad48838886980468) Thanks [@chh-ay](https://github.com/chh-ay)! - Write number text with a purpose-built decimal digit writer instead of Rust's float formatting, so both engines download less: about 7 KB less for the default engine and 5.5 KB less for the full engine after Brotli compression. Results are unchanged: ROUND, ROUNDUP, ROUNDDOWN, FLOOR, CEILING, TEXT, `&`, FIXED, DOLLAR and BAHTTEXT, formulas written back after an edit, and search and filter matches on numbers.

- [#476](https://github.com/chh-ay/sheetwrite/pull/476) [`3938183`](https://github.com/chh-ay/sheetwrite/commit/3938183a5454a08b431bacd060bf2c7eff59d6ce) Thanks [@chh-ay](https://github.com/chh-ay)! - A recalculation in which no formula reads another formula writes each result straight to its cell, without a pass result table or a second write loop. Results are unchanged.

- [#482](https://github.com/chh-ay/sheetwrite/pull/482) [`4a50582`](https://github.com/chh-ay/sheetwrite/commit/4a50582a04d3084915a97565e9f5703c9b64f048) Thanks [@chh-ay](https://github.com/chh-ay)! - Recalculation evaluates formulas in dependency order and writes each result straight to its cell. The per-pass result table is gone, which saves about 4.5 B of retained memory per formula, and formula chains recalculate up to 1.15× faster. Results are unchanged.

- [#677](https://github.com/chh-ay/sheetwrite/pull/677) [`7943738`](https://github.com/chh-ay/sheetwrite/commit/794373859a388ae8e880f83b96a6d4b4e736a45a) Thanks [@chh-ay](https://github.com/chh-ay)! - Reading a paged cell now only stamps its page. The eviction order is kept up to date when pages load, are unpinned or are evicted, so paged reads are cheaper while the same pages are evicted in the same order.

- [#712](https://github.com/chh-ay/sheetwrite/pull/712) [`bcf6344`](https://github.com/chh-ay/sheetwrite/commit/bcf63449cc24a98bf5b1af58106b3bd4fd76d7a7) Thanks [@chh-ay](https://github.com/chh-ay)! - Page loads write paged columns a page at a time instead of one cell at a time. Inserting or deleting columns on a paged sheet renumbers its pages in place, keeping local edits, page pins and access order instead of rebuilding every loaded cell.

- [#717](https://github.com/chh-ay/sheetwrite/pull/717) [`34a78aa`](https://github.com/chh-ay/sheetwrite/commit/34a78aaee4de34a70513cd3f59e9e6fcb3c26768) Thanks [@chh-ay](https://github.com/chh-ay)! - Lookups and single-column folds read a paged sheet's loaded cells in place, as they do on a dense sheet. `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `MATCH`, `XMATCH` and `INDEX` over a fully loaded range of literal values use the shared search index and binary search instead of evaluating the range cell by cell (1,000 exact `VLOOKUP`s over a paged table went from about 377 ms to 0.7 ms), and `SUM`, `COUNT`, `COUNTA`, `AVERAGE`, `MIN` and `MAX` over one paged column fold its clean pages a slice at a time. Results are unchanged.

- [#640](https://github.com/chh-ay/sheetwrite/pull/640) [`468bf60`](https://github.com/chh-ay/sheetwrite/commit/468bf6097784953226fcd916bd2c542bcbfe50e8) Thanks [@chh-ay](https://github.com/chh-ay)! - Move loaded paged rows in place when inserting or deleting rows, retaining local edits, page pins and access order instead of rebuilding every loaded cell. Range load checks scan loaded bits without reading cell values or changing eviction order.

- [#698](https://github.com/chh-ay/sheetwrite/pull/698) [`6bd6ed2`](https://github.com/chh-ay/sheetwrite/commit/6bd6ed27ae829859f09e681b987e781fe84b5012) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula reading one cell of a paged sheet looks the cell up once instead of three times.

- [#423](https://github.com/chh-ay/sheetwrite/pull/423) [`e8f34cd`](https://github.com/chh-ay/sheetwrite/commit/e8f34cde93187376d1c0a2855ef4246aaeaba37a) Thanks [@chh-ay](https://github.com/chh-ay)! - Store paged sheets in flat page, dirty-block and calculated-block directories instead of hash maps. Paged edits, acknowledgements, cache eviction and range reads through formulas get faster. Edit, acknowledgement, eviction and unloaded-cell behavior is unchanged.

- [#533](https://github.com/chh-ay/sheetwrite/pull/533) [`22c6721`](https://github.com/chh-ay/sheetwrite/commit/22c672182ec0c52981e7988705706c82c1825cac) Thanks [@chh-ay](https://github.com/chh-ay)! - Recalculation does less work per formula: marking a formula selected, being evaluated or settled no longer calls out of line, and the cell whose formula is being evaluated (read by `ROW()`, `COLUMN()` and R1C1 references) is kept in one value instead of a list. No formula result changes.

- [#1135](https://github.com/chh-ay/sheetwrite/pull/1135) [`711675e`](https://github.com/chh-ay/sheetwrite/commit/711675e441c3ad4293068e8cb805978ebfeda704) Thanks [@chh-ay](https://github.com/chh-ay)! - A recalculation reports each changed pivot table cell once to chart tracking. Before, every changed output cell was reported twice, so a commit that changed a large pivot did twice the chart matching work and reached the report's limit sooner, which made every chart refresh.

- [#1194](https://github.com/chh-ay/sheetwrite/pull/1194) [`81a0897`](https://github.com/chh-ay/sheetwrite/commit/81a0897f43543250805f4510d509df04e145b178) Thanks [@chh-ay](https://github.com/chh-ay)! - Installing or removing a pivot table's output no longer sorts the output cells before recalculating what reads them. A 100,000-row pivot builds about 2% faster.

- [#1316](https://github.com/chh-ay/sheetwrite/pull/1316) [`412733d`](https://github.com/chh-ay/sheetwrite/commit/412733ddbea0596f02267169960d11a30b862a41) Thanks [@chh-ay](https://github.com/chh-ay)! - A formula preview of CORREL or COVARIANCE over two ranges where one holds a formula charges the cells once. Before, they were charged twice, so a preview of up to 1,000,000 cells could stop with a cost limit at half that size.

- [#1313](https://github.com/chh-ay/sheetwrite/pull/1313) [`e710ee5`](https://github.com/chh-ay/sheetwrite/commit/e710ee566c1d960cff82634b7ab0d0ca27c2ffa7) Thanks [@chh-ay](https://github.com/chh-ay)! - Clearing a range and changing the styles of a range on a sheet that loads its rows from a data source now change every cell or none. When memory ran out part of the way through, the engine reported that nothing happened but kept the cells it had already changed, and those changes were never recorded or sent.

- [#1086](https://github.com/chh-ay/sheetwrite/pull/1086) [`f6f2ded`](https://github.com/chh-ay/sheetwrite/commit/f6f2dede3688977a9160ed5342ecb430758b2308) Thanks [@chh-ay](https://github.com/chh-ay)! - An edit finds the formulas that read a cell through a range much faster when many ranges share the cell's columns or rows, as a SUM across each row does. The engine's range index now scans the axis that ends first instead of always the columns. On a sheet with a SUM in each of 10,000 rows, one transaction of 300 one-cell edits took 406 ms in the engine before and 3.4 ms after. Results and recalculation order do not change.

- [#1313](https://github.com/chh-ay/sheetwrite/pull/1313) [`e710ee5`](https://github.com/chh-ay/sheetwrite/commit/e710ee566c1d960cff82634b7ab0d0ca27c2ffa7) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine refuses version-history range bytes that describe a range of no rows or no columns. Before, it accepted them, and restoring that range computed its last row as one before row 0.

- [#1076](https://github.com/chh-ay/sheetwrite/pull/1076) [`8b480d0`](https://github.com/chh-ay/sheetwrite/commit/8b480d03f060628222bad4f0867eae860bb5be8d) Thanks [@chh-ay](https://github.com/chh-ay)! - A remote edit recalculates only the formulas that read the cells it writes. Before, every remote cell edit that a `SyncCoordinator` applied recalculated every formula on its sheet. The engine gains `beginRemoteLoad`, which the store calls for remote operations instead of `beginPageLoad`: their writes still keep cells with an unacknowledged local edit. Snapshot and datasource page loads still recalculate the whole sheet, and so does a remote edit that writes more than about one cell per 64 formulas of its sheet, where that is cheaper. Values do not change.

- [#659](https://github.com/chh-ay/sheetwrite/pull/659) [`20807c7`](https://github.com/chh-ay/sheetwrite/commit/20807c767aabf2947595e3d9c9d277a0daca728b) Thanks [@chh-ay](https://github.com/chh-ay)! - A batch of formula edits no longer leaves a removed dependency behind. When one recalculation followed more than 16 formula changes reading cells in the same 256-row block of a column, a formula that stopped reading a cell below the others could still be recalculated whenever that cell changed.

- [#1139](https://github.com/chh-ay/sheetwrite/pull/1139) [`9f61f8f`](https://github.com/chh-ay/sheetwrite/commit/9f61f8fb1d184fc77a926650b7112b69ce234b29) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbooks with repeated formulas load faster. A formula that repeats an earlier one with other cell references, as in a filled column, gets a copy of that formula's parsed form instead of being read again. Loading 100,000 such formulas takes about 40% less time.

- [#1162](https://github.com/chh-ay/sheetwrite/pull/1162) [`e06a4b7`](https://github.com/chh-ay/sheetwrite/commit/e06a4b786b93a95d4fc7f6c591f9321e7f585fd7) Thanks [@chh-ay](https://github.com/chh-ay)! - ROUND, ROUNDUP, ROUNDDOWN, FLOOR and CEILING are faster. They keep Excel's decimal results, such as `ROUND(1.005,2)` giving 1.01, but no longer turn each number into text and back. Recalculating 10,000 `ROUND` formulas takes about 40% less time.

- [#1194](https://github.com/chh-ay/sheetwrite/pull/1194) [`81a0897`](https://github.com/chh-ay/sheetwrite/commit/81a0897f43543250805f4510d509df04e145b178) Thanks [@chh-ay](https://github.com/chh-ay)! - Recalculating OFFSET and INDIRECT formulas no longer copies each formula's tree twice. 100,000 `=OFFSET(…)` or `=INDIRECT(…)` cells recalculate about 25–30% faster.

- [#593](https://github.com/chh-ay/sheetwrite/pull/593) [`36b9872`](https://github.com/chh-ay/sheetwrite/commit/36b98722374c4a583b331124807c3a3d453701be) Thanks [@chh-ay](https://github.com/chh-ay)! - Single-cell named ranges and table references now return scalar results without creating a one-cell spill owner. References spanning several cells still spill.

- [#711](https://github.com/chh-ay/sheetwrite/pull/711) [`f88abe8`](https://github.com/chh-ay/sheetwrite/commit/f88abe8f838e4205516e9a7801f91d1589a1f238) Thanks [@chh-ay](https://github.com/chh-ay)! - The engine is smaller: the dependency index and the recalculation bookkeeping sort through the shared sorts instead of a copy of the sort for each list. Results and memory use are unchanged.

- [#1314](https://github.com/chh-ay/sheetwrite/pull/1314) [`23f7b56`](https://github.com/chh-ay/sheetwrite/commit/23f7b56beecf1b2f16231c19bd36c5985fc4124d) Thanks [@chh-ay](https://github.com/chh-ay)! - LARGE, SMALL and RANK.EQ formulas that read the same range recalculate much faster. When more than one of them reads a range of plain values, the range is sorted once per recalculation and each formula finds its answer in the sorted list instead of reading every cell. 2,000 RANK.EQ and 2,000 LARGE formulas over one 4,000-row column recalculate about 25 times faster.

- [#696](https://github.com/chh-ay/sheetwrite/pull/696) [`7b92775`](https://github.com/chh-ay/sheetwrite/commit/7b92775e23f6aa4d4ecb6bca844f6dc916c55324) Thanks [@chh-ay](https://github.com/chh-ay)! - Sorting rows is about twice as fast for text, mixed and multi-column keys, and for number columns under 4,096 rows, and the engine is about 5 KB smaller (Brotli). Rows keep the same order. A NaN stored with `setNumber` now sorts after every other number; before, its place depended on the sort.

- [#643](https://github.com/chh-ay/sheetwrite/pull/643) [`e7dc14e`](https://github.com/chh-ay/sheetwrite/commit/e7dc14e5184d672b77e8f278ab8d224776705803) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula string literals share their text with evaluated values instead of allocating and copying it on each recalculation. This makes formulas such as `=A1&" "&B1` faster without changing their results. Formula memory accounting includes the shared string's reference counts.

- [#737](https://github.com/chh-ay/sheetwrite/pull/737) [`a4e9d2d`](https://github.com/chh-ay/sheetwrite/commit/a4e9d2d27d05371c5737b4eb9d57d93f962477cf) Thanks [@chh-ay](https://github.com/chh-ay)! - The full engine is about 2 KB smaller (Brotli): SORTBY, GROUPBY, PIVOTBY, FREQUENCY, MODE.MULT and pivot tables sort through the shared sorts instead of their own copies. Results are unchanged, except that pivot child groups which compare equal now keep the order they were first seen in.

- [#1194](https://github.com/chh-ay/sheetwrite/pull/1194) [`81a0897`](https://github.com/chh-ay/sheetwrite/commit/81a0897f43543250805f4510d509df04e145b178) Thanks [@chh-ay](https://github.com/chh-ay)! - Formulas that name another sheet look up ASCII sheet names without decoding them character by character. Loading 100,000 `=Data!A1+Data!B1` formulas takes about 5% fewer instructions.

- [#687](https://github.com/chh-ay/sheetwrite/pull/687) [`7e65201`](https://github.com/chh-ay/sheetwrite/commit/7e652018cbee5a927eaeaf8ac54df3294c74d961) Thanks [@chh-ay](https://github.com/chh-ay)! - `setSheetName` returns whether it named the sheet. Like `renameSheet`, it refuses an empty name, a name another sheet holds in any case, and another sheet's id.

- [#1314](https://github.com/chh-ay/sheetwrite/pull/1314) [`23f7b56`](https://github.com/chh-ay/sheetwrite/commit/23f7b56beecf1b2f16231c19bd36c5985fc4124d) Thanks [@chh-ay](https://github.com/chh-ay)! - Workbooks whose formulas repeat a reference to another sheet, such as `=Data!A1+Data!B1` filled down a column, load faster: those formulas now reuse the parsed form of the formula before them, as formulas without a sheet name already did. A reused form is checked against the sheets the workbook has, so a renamed or added sheet still binds correctly.

- [#1317](https://github.com/chh-ay/sheetwrite/pull/1317) [`52b6cb0`](https://github.com/chh-ay/sheetwrite/commit/52b6cb0b518ea6a68619dbb043e8d519539e05dc) Thanks [@chh-ay](https://github.com/chh-ay)! - Editing one formula is as fast as before the faster loading of filled formula columns: the shortcut that compares a formula with the shape the one before it matched now runs only while formulas repeat that shape.

- [#463](https://github.com/chh-ay/sheetwrite/pull/463) [`dd49f28`](https://github.com/chh-ay/sheetwrite/commit/dd49f284abd25aefae57d78abdde762ac26aedf5) Thanks [@chh-ay](https://github.com/chh-ay)! - Parse formulas in one pass: the parser reads tokens as it lexes them and climbs operator precedence in one loop, and ingest resolves sheets, defined names and table references only for formulas that hold them. Formula loading gets faster; parsed formulas, errors and formula-help messages are unchanged.

- [#586](https://github.com/chh-ay/sheetwrite/pull/586) [`4dc6ace`](https://github.com/chh-ay/sheetwrite/commit/4dc6ace23ba8d3136d533df3fb7d1ef7e7a7dc53) Thanks [@chh-ay](https://github.com/chh-ay)! - `SORT` and `UNIQUE` over a `FILTER` or `UNIQUE` that returns fewer rows than its range, such as `=SORT(UNIQUE(A1:A100))` with repeated values or `=SORT(FILTER(…))`, now return the sorted or distinct rows instead of `#REF!`.

- [#595](https://github.com/chh-ay/sheetwrite/pull/595) [`117bd24`](https://github.com/chh-ay/sheetwrite/commit/117bd242fe39eba7e13a358fad5c01464b342956) Thanks [@chh-ay](https://github.com/chh-ay)! - Loading a snapshot, pasting or writing a block of cells, and loading pages from a datasource with the default dense storage are faster: plain values (numbers, text, `TRUE`/`FALSE` and blanks) are now written one column at a time instead of one cell at a time. Results are unchanged. Writes that include formulas or cell references, sheets that show spilled formula results, and paged datasources still write one cell at a time.

- [#592](https://github.com/chh-ay/sheetwrite/pull/592) [`805b9a7`](https://github.com/chh-ay/sheetwrite/commit/805b9a75f4691f6f3f98095ac621a376bd093312) Thanks [@chh-ay](https://github.com/chh-ay)! - Spilled arrays record which cells they own as one row run per column instead of one entry per cell, so installing, clearing and resizing a spill does less work and a large spill keeps a few bytes of ownership state instead of megabytes. Results do not change.

- [#647](https://github.com/chh-ay/sheetwrite/pull/647) [`b4f1387`](https://github.com/chh-ay/sheetwrite/commit/b4f13873c3caf5439556a9540add5f1f1a8520ce) Thanks [@chh-ay](https://github.com/chh-ay)! - A dynamic array that grows or shrinks, such as a `FILTER` whose condition changes for one row, now wakes only the formulas that read a cell whose value changed. Before, every formula that read any spilled cell recalculated. A 100,000-row `FILTER` that gains or loses one row recalculates about twice as fast. Results do not change.

- [#665](https://github.com/chh-ay/sheetwrite/pull/665) [`18c3ae4`](https://github.com/chh-ay/sheetwrite/commit/18c3ae455fdd94cce074275c5e69abaab92540f5) Thanks [@chh-ay](https://github.com/chh-ay)! - `FILTER`, `SORT`, `UNIQUE`, `TAKE`, `DROP` and `CHOOSEROWS` now pick rows of the array they read instead of copying it, so a chain of these functions copies its result once, when it spills. Array constants such as `{1,2;3,4}` are no longer copied when a formula reads them. Formulas that chain these functions over large ranges recalculate a few percent faster and allocate less. Results do not change.

- [#355](https://github.com/chh-ay/sheetwrite/pull/355) [`5ea7336`](https://github.com/chh-ay/sheetwrite/commit/5ea7336d7602697a123a5f6594e6c77924e5a415) Thanks [@chh-ay](https://github.com/chh-ay)! - Sort spill rows by their displayed values instead of treating projected children as blank sources. Preserve stable ties, multi-key ordering, and filter-then-sort behavior without adding a sort cache or per-row ownership lookup.

- [#621](https://github.com/chh-ay/sheetwrite/pull/621) [`02ce5a8`](https://github.com/chh-ay/sheetwrite/commit/02ce5a8049aaabf34b5533356676f0dedbe81b39) Thanks [@chh-ay](https://github.com/chh-ay)! - MEDIAN, MODE.SNGL, LARGE, SMALL, RANK.EQ, PERCENTILE.INC, QUARTILE.INC, STDEV, VAR, GEOMEAN, CORREL and COVARIANCE read the numbers of their range arguments in place, without copying each cell first. Results are unchanged.

- [#300](https://github.com/chh-ay/sheetwrite/pull/300) [`cfc6d1f`](https://github.com/chh-ay/sheetwrite/commit/cfc6d1fae12c8e3fd6b68db0b93af83a1ccb531e) Thanks [@chh-ay](https://github.com/chh-ay)! - A row or column insert that a sheet cannot hold changes nothing. `addRows`, `removeRows`, `insertCols` and `removeCols` return `false` for a dense sheet that would pass its cell limit or a row count that overflows, and the store rejects the operation instead of moving formulas, charts or metadata for cells that did not move. `addPagedSheet` throws for a chunk size above 1048576 rows.

- [#638](https://github.com/chh-ay/sheetwrite/pull/638) [`1061433`](https://github.com/chh-ay/sheetwrite/commit/1061433bdafaa0650661a8986ec3d32149854b2f) Thanks [@chh-ay](https://github.com/chh-ay)! - SUBTOTAL over references is faster on sheets with hidden or filtered rows: it steps over hidden rows a block at a time and only checks formula cells for a nested SUBTOTAL. AGGREGATE skips hidden rows the same way. Results are unchanged.

- [#518](https://github.com/chh-ay/sheetwrite/pull/518) [`3978341`](https://github.com/chh-ay/sheetwrite/commit/3978341c92da5578cccd166568eb7dfcddf7d17e) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT` and `COUNTA` over a single column of typed-in numbers and empty cells read the column as one slice, with one check for the whole column, instead of cell by cell. The sum still adds in row order, so results do not change.

- [#521](https://github.com/chh-ay/sheetwrite/pull/521) [`2d17ed1`](https://github.com/chh-ay/sheetwrite/commit/2d17ed18937ce2c832517d67d18de166b7a9f3b2) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUMPRODUCT` over single columns of typed-in numbers and empty cells multiplies the columns as slices, with one check of each column's cell types and one check of the total, instead of checks on every product. The products and the total add in the same order, so results do not change.

- [#1316](https://github.com/chh-ay/sheetwrite/pull/1316) [`412733d`](https://github.com/chh-ay/sheetwrite/commit/412733ddbea0596f02267169960d11a30b862a41) Thanks [@chh-ay](https://github.com/chh-ay)! - TEXT chooses the section of a number format by its condition, such as `[>=100]` or `[=1]`, as Excel and the grid do: `=TEXT(50,"[>=100]0;0.00")` is "50.00" and `=TEXT(3,"[=1]0"" day"";0"" days""")` is "3 days".

- [#471](https://github.com/chh-ay/sheetwrite/pull/471) [`9ba077c`](https://github.com/chh-ay/sheetwrite/commit/9ba077c00fa532b1a7264952606d36cd361d5fae) Thanks [@chh-ay](https://github.com/chh-ay)! - TEXT returns `#NUM!` when a percent code takes the number past the largest double, for example `=TEXT(1.7E+308,"0%")`. The engine stopped with an error before.

- [#684](https://github.com/chh-ay/sheetwrite/pull/684) [`b368152`](https://github.com/chh-ay/sheetwrite/commit/b368152d58a0e6b1facb0878bee2951c363284e0) Thanks [@chh-ay](https://github.com/chh-ay)! - Restoring engine memory refuses a cell kind the store cannot hold in paged storage too, as it already did for dense storage.

- [#1194](https://github.com/chh-ay/sheetwrite/pull/1194) [`81a0897`](https://github.com/chh-ay/sheetwrite/commit/81a0897f43543250805f4510d509df04e145b178) Thanks [@chh-ay](https://github.com/chh-ay)! - Restoring an engine from its saved memory state reads the input's length once instead of asking JavaScript on every read. Restoring 100,000 formulas is about 10% faster.

- [#402](https://github.com/chh-ay/sheetwrite/pull/402) [`bc7ca0d`](https://github.com/chh-ay/sheetwrite/commit/bc7ca0deddf6ee4b054123a7480f36211e8ffd77) Thanks [@chh-ay](https://github.com/chh-ay)! - `SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT` and `COUNTA` read range cells from the stored kind and payload arrays instead of building a value per cell. `SUM` over several ranges, or ranges mixed with scalar arguments, folds every argument in order into one running sum, with the same text, logical and error rules. Formulas that sum the same range of plain values in one recalculation share one scan. The range sum cache that lived across recalculations is removed.

- [#1316](https://github.com/chh-ay/sheetwrite/pull/1316) [`412733d`](https://github.com/chh-ay/sheetwrite/commit/412733ddbea0596f02267169960d11a30b862a41) Thanks [@chh-ay](https://github.com/chh-ay)! - UNIQUE always keeps an empty cell apart from 0, "" and FALSE, as Excel does. Before, they merged only when their hashes happened to collide.

- [#519](https://github.com/chh-ay/sheetwrite/pull/519) [`411f4e4`](https://github.com/chh-ay/sheetwrite/commit/411f4e4131907e2fe0108beaf3a5ec8ea2b5801b) Thanks [@chh-ay](https://github.com/chh-ay)! - Ordering a recalculation of formulas that read other formulas no longer looks up the address of every formula it orders. A formula that a row or column insert would move onto another formula's cell is now removed instead of being left behind outside the sheet's formula list. No formula result changes.

- [#1183](https://github.com/chh-ay/sheetwrite/pull/1183) [`807cb6f`](https://github.com/chh-ay/sheetwrite/commit/807cb6f4d8cabe8b071a22b7c2f397dd4abbb2b1) Thanks [@chh-ay](https://github.com/chh-ay)! - wasm-opt runs its passes until the engine stops shrinking: the default engine's WASM is 0.7 KB smaller and the full engine's 1.7 KB (Brotli).

- [#1299](https://github.com/chh-ay/sheetwrite/pull/1299) [`a3b9537`](https://github.com/chh-ay/sheetwrite/commit/a3b95378a98684c288bd76aa45b30212e6e4e74d) Thanks [@chh-ay](https://github.com/chh-ay)! - Scrolling reads each visible window faster. The engine writes a window's cells straight into the buffer it hands to the page, instead of filling five lists first and then copying them into that buffer one value at a time. Reading a 50-row window of five columns takes about half as long inside the engine.

- [#356](https://github.com/chh-ay/sheetwrite/pull/356) [`8ebfd62`](https://github.com/chh-ay/sheetwrite/commit/8ebfd62869f3bce4eb86123520ea0e155247707e) Thanks [@chh-ay](https://github.com/chh-ay)! - Write cell formulas with Excel's future-function and local-binding prefixes, including LET, LAMBDA, XLOOKUP, FILTER and SORT, and remove those prefixes on import. Cells and defined names now share the engine converter, including the A1# spill spelling.
  
  Convert each workbook's distinct formulas in one batch instead of crossing the JavaScript-to-WASM boundary for every cell. Reuse an initialized engine or retire a temporary conversion instance. Formula-free workbooks, including workbooks with only range names, do not load an engine.

- [#914](https://github.com/chh-ay/sheetwrite/pull/914) [`39467cc`](https://github.com/chh-ay/sheetwrite/commit/39467ccb6246ac0ad1d8e3cc8598ca01ad856185) Thanks [@chh-ay](https://github.com/chh-ay)! - XLSX export now marks formulas whose result is an array, such as `=SEQUENCE(3)`, `=FILTER(...)` or `=A1:A3`, as Excel dynamic arrays, so Excel spills them instead of showing `=@SEQUENCE(3)` and one value. Each such cell gets `cm="1"` and `<f t="array">`, and the workbook gets the `xl/metadata.xml` part, as Excel 365 writes them. Exporting a grid also writes each spill's range and the values it shows in the cells it covers. Formulas with one value stay plain, and a workbook without array formulas has no metadata part.
  
  XLSX import reads Excel's dynamic arrays as formulas that spill again, without the cached values of the cells they cover. Legacy array formulas (Ctrl+Shift+Enter, `t="array"` without `cm`) are still kept as text with a warning.
  
  The engines have two new exports for this: `xlsxArrayFormulas` and the `CellStore` method `spillRanges`. Core's `XlsxFormulaEngine` has the matching `arrayFormulas(formulas)`.

## 0.6.1

### Patch Changes

- [#234](https://github.com/chh-ay/sheetwrite/pull/234) [`1ceb09a`](https://github.com/chh-ay/sheetwrite/commit/1ceb09a7567a99292744d8b4fd459ffc0c73b3fb) Thanks [@chh-ay](https://github.com/chh-ay)! - Recalculate faster after many single-cell writes followed by a bulk write.

- [#235](https://github.com/chh-ay/sheetwrite/pull/235) [`3df2d80`](https://github.com/chh-ay/sheetwrite/commit/3df2d80d6b670d41ba5b18954befe281694a2ddd) Thanks [@chh-ay](https://github.com/chh-ay)! - Value edits in a workbook without formulas or pivot tables no longer run the formula recalculation pass. The pass is the largest function of the engine, and the WebAssembly runtime compiled it while the first edits ran, so the first thousands of edits of a data grid were slower than in 0.5.4. Calculated values and edit results do not change.

## 0.6.0

### Minor Changes

- 9dc3ab1: Add reference-valued `OFFSET(reference, rows, cols, [height], [width])` and `INDIRECT(text, [a1])` in both engines and formula autocomplete. Their results can feed reference-taking functions, `LAMBDA`, `MAP` and the other array helpers, or spill multiple cells; a one-cell result is a plain value, not a spill. Both functions are volatile and recalculate with their dependents after every source-changing edit; runtime dependency cycles return `#CYCLE!`.
  
  `OFFSET` inherits omitted dimensions from its source reference and requires positive height and width. Out-of-grid bounds return `#REF!`; nonpositive dimensions, nonnumeric offsets or a non-reference first argument return `#VALUE!`. `INDIRECT` accepts A1 or R1C1 notation, including relative R1C1 coordinates, sheet-qualified references, defined names and table references. Invalid targets and external workbook references return `#REF!`. Reference text is not rewritten by fill, copy or structural edits. Existing sheet, range and spill limits still apply.
  
  OFFSET and INDIRECT are volatile, as in Excel. The engine does not record the cells they read as graph edges. Each edit recalculates them again, so a moved or edited target always shows. Workbooks without these functions do not pay this cost. `recompute(sheet)` on a sheet with volatile formulas also recalculates the volatile formulas on every other sheet, because Excel recalculates volatile functions for the whole workbook. A reference to another sheet then stays current.
- 0b5cc2d: Add iterative calculation for circular references, as in Excel. The new `setCalculation` document operation sets `{ iterate, maxIterations, maxChange }`. The defaults are the Excel defaults: off, 100 iterations, and a maximum change of 0.001. When iteration is off, a circular reference shows `#CYCLE!`, as before. When it is on, the engine calculates each circular reference again until no value changes by more than `maxChange`, or until `maxIterations` passes are done. A cycle that does not settle keeps the values of its last pass. Formulas that read a cycle calculate once, after it settles. `OFFSET`, `INDIRECT` and volatile functions work inside a cycle, and a cycle that only `OFFSET` or `INDIRECT` closes also iterates.
  
  The setting is undoable and is part of the workbook snapshot as `workbook.calculation`. Snapshots of workbooks with the default setting do not change. XLSX import reads `iterate`, `iterateCount` and `iterateDelta` from `<calcPr>`, and export writes them. The WASM `CellStore` has the new `setIterativeCalculation` method. Core exports `CalculationSettings`, `DEFAULT_MAX_ITERATIONS`, `DEFAULT_MAX_CHANGE` and `MAX_ITERATIONS`.
  
  The engine finds circular references once per recalculation, only when the dependency check finds a cycle, so workbooks without one do no extra work.
- 34bdcba: The engine exports 10 fewer `CellStore` methods. Sheetwrite did not call them, so the grid and store APIs do not change. Removed: `canDirtyCell`, `dirtyRevision`, `markCellCleanRevision`, `hydratePageNumbers`, `hydratePageStringsPacked`, `spillOwnerCoordinates`, `isSheetAlive`, `pinRange`, `styleIdAt` and `sortRows`. If you call the engine directly, use `sortRowsMulti` with one key instead of `sortRows`, `getCell(...).style` instead of `styleIdAt`, and `setSparseBlock` inside `beginPageLoad`/`commitSources` instead of `hydratePage*`. Paged sheets no longer keep caller-owned `pinRange` pins. Viewport and read-window pins work as before.
  
  Remove the unused `SourceSnapshot.byteLength()` metric too. Source snapshots still expose all formula, reference and spill arrays. `RangeSnapshot.byteLength()` is unchanged.
- 0f36fda: Add the Excel reference operators. A space between two references is the intersection operator: `=SUM(A1:C3 B2:D4)` adds the cells that both ranges cover. When the references share no cell, or are on different sheets, the result is `#NULL!`. Spaces around other operators, after commas and before `)` do not change.
  
  A comma inside parentheses that are not a function call is the union operator: `=SUM((A1:A2,C1:C2))`. `SUM`, `COUNT`, `AVERAGE`, `MAX`, `MIN`, `SMALL`, `LARGE` and the other functions that read lists of values accept a union. `INDEX` has the optional `area_num` argument, which selects one area of a union. The new `AREAS` function counts the areas of a reference. A union in a position that needs one range, such as a `VLOOKUP` table, returns `#VALUE!`.
  
  A 3-D reference such as `=SUM(Jan:Mar!B2)` or `=SUM('Jan:Q1 Close'!A1:B2)` reads the same cells on every sheet from the first to the last sheet in tab order. `SUM`, `AVERAGE`, `COUNT`, `COUNTA`, `MAX`, `MIN`, `PRODUCT`, `STDEV.S`, `STDEV.P`, `VAR.S` and `VAR.P` accept 3-D references; other positions return `#VALUE!`. When you insert, move or delete a sheet inside the span, the result changes as in Excel. When you delete or move an endpoint sheet, the formula moves to the nearest sheet inside the span. A rename keeps the formula valid. When every sheet of the span is deleted, the reference becomes `#REF!`. Row and column edits on one sheet do not change a 3-D reference.
  
  The three operators record only the cells they read, so an edit recalculates only the formulas that it can change. A tab move updates the dependencies of the affected formulas only. When a tab move rewrites a 3-D reference, undo restores the original formula text. XLSX import and export keep these formulas as Excel text. The WASM `CellStore` has the new `setSheetOrder` and `sheetSpanFormulaCells` methods; core calls them when tabs are added, moved or restored.
- bcfe991: Add `RAND` and `RANDBETWEEN`, and make volatile formulas recalculate after each edit. `RAND`, `RANDBETWEEN`, `TODAY` and `NOW`, and the formulas that read them, now recalculate in every transaction that changes a cell, as in Excel. Before, they recalculated only when the host called `recalculateVolatile`. A transaction without cell changes recalculates nothing. Workbooks without volatile formulas do no extra work, and the extra work of an edit grows only with the number of volatile formulas and their dependents.
  
  `RANDBETWEEN(bottom, top)` rounds `bottom` up and `top` down. It returns `#NUM!` for an empty interval and `#VALUE!` for a bound that is not a number.
  
  Add `FORMULATEXT`, `ISFORMULA`, `HYPERLINK` and `CELL`. `FORMULATEXT` returns the formula of a cell, or `#N/A` when the cell holds no formula. `HYPERLINK` returns its friendly name, or the link when there is no friendly name; the grid does not open the link. `CELL` supports the info types `address`, `col`, `contents`, `row` and `type`; other info types return `#VALUE!`. Formula autocomplete offers all six functions.
- bcfe991: `TODAY` and `NOW` now read the clock once in each recalculation, as in Excel. Every `TODAY` and `NOW` in one recalculation uses the same time. Before, they used only the time from the last `recalculateVolatile` call. `recalculateVolatile(date)` still uses the time you give it, until the next edit.

### Patch Changes

- 34bdcba: Column aggregates (`SheetwriteStore.aggregate`, the engine's `aggregate`, used by grid aggregates and status totals) now give the same result on dense sheets as on paged sheets, as Excel does. On a dense sheet, a formula that returns TRUE or FALSE counted as 1 or 0, and a formula that returns a blank counted as 0; both are now ignored. Values that a formula spills into other cells were skipped; they now count.
- 34bdcba: Dense column readers now skip the general paged-cell path where it is not needed. Style scans skip equal adjacent ids. Ordered data-edge scans classify literal kinds without resolving each cell. Text filters and numeric sort-key scans use dense slices. Paged sheets keep their load checks and eviction order. Values, style ids, sorting and navigation results do not change.
- 8d70aae: Package READMEs and API doc comments link to the restructured documentation pages.
- 34bdcba: Column aggregates (`SheetwriteStore.aggregate`, the engine's `aggregate`) on dense sheets are fast again. Since the cell storage split, they read each cell through the general cell reader. On a 100,000-row column, SUM was 2.6× slower than in 0.5.4, and COUNT over mixed values was 6× slower. They now scan the column directly. Results do not change.
- b6f333c: Add saved pivot-table calculation to the full engine. Share grouping rules with PIVOTBY. Update only affected groups after source edits, and keep MIN, MAX, and DISTINCTCOUNT correct when values are removed. Add SUM and AVERAGE values exactly and round them one time, so edits give the same result as a new calculation. Include pivot caches in memory statistics.
  
  Keep pivot output in spill state, not in formula sources. Retry output after a blocker is cleared. Recalculate formula sources and dependent formulas, retain colliding anchors after structural edits, and rebuild caches after engine memory transfer. The default engine does not include pivot calculation.
- ec8e0ee: Large undo restores the saved range directly from its packed engine snapshot instead of decoding and re-applying a JSON block, and the restore payload sent to listeners and sync is measured once instead of being walked at every layer. In local runs, undo of a 1,000,000-cell clear was 2–6× faster and the memory it added during undo fell from about 310 MiB to about 190 MiB. Undo history now also drops its oldest entries once retained range snapshots pass 256 MiB (about twenty million-cell clears); the newest entry always stays undoable. `restoreRange` now applies the same source, reference and dirty-capacity rules as a packed block write, so a local undo and its replay on another peer give the same state.
  
  The 256 MiB policy uses engine-reported snapshot payload bytes, not total retained process memory. It excludes cloned formula ASTs and JavaScript patch/redo payloads, which remain bounded only by the 200-entry limit.
  
  Formula-free packed writes and restores select their source-free cell loop once per range, avoiding repeated formula-map checks and kind normalization during large imports.
- 957b82f: Use coordinate-keyed hashing for engine cell indexes while retaining randomized hashing for workbook text. Content clears, packed writes, and column writes retain unrelated calculated values and spills and recalculate only their dependent formulas, including cross-sheet and range readers. Large rectangles use bounded range dirty tracking instead of whole-sheet invalidation; style-only clears do not invalidate calculations.
  
  Consolidate engine ownership: CellStorage owns paged storage and local dirty overlays; graph owns formula entries, the dependency index, and recompute dirty state; spill admission accesses cells through storage; window owns conditional-rule caching. Dirty-state memory accounting and internal memory transfers preserve the active cell, rectangle, or whole-sheet representation.
  
  Pack formula source errors, volatility, spill-reference and array-production predicates, and persisted source kind into one byte of per-formula metadata. Parsed formula entries retain the owned source string without copying it; persisted engine-transfer bytes remain unchanged.
  
  Formula edits, clears, column loads and range restores patch the dependency index in place instead of rebuilding it for the whole workbook; only structural edits or a batch that rewrites a large share of the formulas rebuild it.
  
  Circular-reference and nesting-depth checks no longer overflow the stack on long formula chains, and many formulas reading the same large overlapping ranges no longer take quadratic memory.
  
  Release oversized dependency-reader allocations after topology edits. Dense streamed ranges use their existing source slices without a per-column page cache, and paged readers cap their temporary run cache.
  
  Literal-only block writes and history restores on dense sheets write storage column by column instead of cell by cell, and `SUM` reads literal cells without resolving their calculated kind.
- 3bdb073: The packages are smaller to install. The code is not minified and stays readable.
  
  - `@sheetwrite/core` is 1.83 MB → 1.55 MB unpacked (387 KB → 350 KB packed), with 214 → 157 files.
  - The packages publish only the type declarations that their entry points use. Core no longer ships 57 internal declaration files (117 KB), and `@sheetwrite/xlsx` no longer ships 8. You cannot import these files through the package `exports`, so no types change.
  - The published JavaScript uses 2-space indentation instead of 4. This saves 155 KB in core and 20 KB in `@sheetwrite/xlsx`.
  - `@sheetwrite/wasm` and `@sheetwrite/formulas` no longer publish `pkg/sheetwrite_wasm_bg.wasm.d.ts` (14 KB each). No entry point refers to it, and `sheetwrite_wasm.d.ts` has the same types.
- 064fe74: Fix render windows that painted columns past the sheet's last column, rows past its end, and unloaded cells with the first styled cell's fill and borders. Those cells now read as unstyled.

## 0.5.4

### Patch Changes

- aba7c92: Release with the other packages so all seven share one version. The engine does not change.

## 0.5.3

### Patch Changes

- 885b764: Package READMEs show npm, pnpm, Yarn, and Bun install commands, and the core and WASM READMEs explain how to select the full formula engine.
- 222a3f8: Publish readable JavaScript again. 0.5.2 removed whitespace from the published files, so stack traces pointed into one long line and the code in `node_modules` was hard to read and debug. Your bundler still minifies your app build. Module paths, exports, and type documentation do not change.

## 0.5.2

### Patch Changes

- 2e4231c: Remove comments and extra whitespace from published JavaScript to reduce package download and installed sizes. Keep module paths, exported names, type documentation, and WebAssembly binaries unchanged.

## 0.5.1

### Patch Changes

- 7d9b52a: Add checked API examples and links for grid setup, data, synchronization, framework components, engine selection, and XLSX import and export.
- c8db125: Read literal cell values directly to restore column sum performance and reduce sort overhead. Skip unused count and minimum/maximum work when computing a column sum. Keep calculated values on the formula-aware read path.

## 0.5.0

### Minor Changes

- a320510: Apply formula operators to each array element. Scalars and single rows or columns expand to match the other operand. Array results spill into adjacent cells and work as arguments to functions that accept arrays.
- 9915236: Add `releaseEngineMemory()`. Call it when the app is idle, for example after a large clear or after a big sheet closes. It moves every live store into a fresh WASM instance and lets the browser free the old instance's memory, which a WASM instance never gives back by itself. Cached formula results, loaded datasource pages, unsaved edits and undo/redo history move with the stores. If any store cannot move, all stores stay on the old instance and nothing changes. The returned report gives the WASM bytes before and after and the pause.
  
  After a three-column, million-row sheet is cleared down to ten rows, WASM memory drops from 173 MiB to 38 MiB, the size of a freshly built store with the same content. Release never makes WASM memory larger. The pause grows with the live data: about 50 ms in that case, and up to about 270 ms when undo history for the cleared million rows is kept.
  
  Both engine loaders can create independent instances from shared compiled code. For direct engine use, `load()`, `isLoaded()`, `initSync()` and the synchronous exports keep working. The default engine grows by about 9 KB (Brotli).
  
  **Breaking:** core now owns its own engine instance, so `await initSheetwrite()` is required before you create a Grid or a `SheetwriteStore`. Calling only `load()` from `@sheetwrite/wasm` or `@sheetwrite/formulas` no longer initializes core; the error message now says so. Apps that already call `initSheetwrite()` need no change.
- 11e9336: Keep calculated formula values and spill output separate from written cell sources. Hydrating a source into spill output now preserves the source and reports `#SPILL!`; paged formulas request unknown spill destinations as calculation prerequisites. History captures source cells rather than calculated output, including fallback history for custom stores.
  
  For direct `CellStore` users, finish staged edits or page loads with `commitSources()`, which completes recalculation and collects eligible string-pool garbage after local edits. Page loads retain the existing deferred-collection policy. This replaces `endMutation()`, `endPageLoad()`, and `recomputeChanged()`. `admitSourceRange()` checks spill admission in Rust without transferring an owner window.
  
  Bulk source loads invalidate calculated output once per range, avoiding per-cell spill teardown and redundant dirty-cell tracking before whole-sheet recalculation.
  
  Formula range evaluation decodes literal source payloads directly, keeping calculated-overlay resolution off literal scans while retaining source precedence for spill output.
  
  Calculated errors share the same tagged overlay slots as other formula results, avoiding a separate error hash table and its per-result allocation and lookup costs.
  
  Engine memory release transfers calculated overlay slots and spill ownership independently of source storage, preserving cached volatile values, calculated errors, blocked spills, and compact undo history without recalculation.
- cf1a10c: Load the off-screen cells that visible formulas read. With a windowed datasource, a formula that read a column outside the visible columns showed `#LOADING!` forever, because nothing requested that column for those rows. The Grid now asks the engine which same-sheet cells the visible formulas read, including cells reached through other formulas, and loads them with the window. A cell budget equal to the prefetch byte limit bounds this work, so a whole-column read cannot make one window load the full column. Reads from other sheets are not loaded.
  
  `CellStore` in `@sheetwrite/wasm` adds `formulaReadBands`.
- 2b5f1eb: Faster bulk loading through packed block writes.
  
  - **Breaking for direct `@sheetwrite/wasm` users:** `CellStore.setBlock` is removed. Use `CellStore.setBlockPacked`, which takes the text of every string cell as one UTF-8 buffer plus byte offsets instead of one JavaScript string per cell. `setColumnBlockPacked` takes the same input in column-major order. Code that uses Sheetwrite through `@sheetwrite/core` or a framework adapter needs no change.
  - New engine exports: `setBlockPacked`, `setColumnBlockPacked`, `loadedSpans` (loaded row runs of one column) and `cellSnapshots` with its `CellSnapshot` result (packed old values for detailed change events).
  - Core loads columnar data column by column without a row-major copy, reads old values in bulk when detailed change capture is on, and reconciles paged residency with one call per column.
  
  Measured in alternating runs: loading 100,000 to 1,000,000 rows is 26–35% faster, number-only loading is 56–59% faster, a detailed-capture block write is 10% faster, and revisiting an evicted paged band needs 108 residency checks instead of 1,026.
- bc7bc53: Reclaim obsolete text after committed edit transactions when dead storage exceeds the collection thresholds. History snapshots own their text, and raw string IDs and worker frames carry a pool epoch so caches remain correct after collection. Explicit string compaction now also reclaims unreachable text.

### Patch Changes

- f25513a: Support array constants in formulas. Preserve their row and column shape for spills and array arguments, and preserve their values through formula edits and XLSX round trips.
- 0241abd: Allocate dense calculated values in lazy 512-cell chunks instead of reserving an entire sheet on its first formula. Empty chunks are released when spills shrink, and memory-release transfers retain only populated chunks.
  
  Track live chunks so empty-overlay reads and source writes keep their fast paths. Resolve scalar spill kinds and payloads together to avoid repeated chunk lookups. Avoid wide range-cache allocations for single-row scans, and check paged-cell load state before reading its payload.
- 837eb95: Store analysis function names as compact registry identifiers. This keeps function values small when the full engine is selected. Formula names and results do not change.
- 1240c84: Reduce repeated indexing in matrix calculations and avoid allocation in sums of squares.
- ed66b6d: Faster formulas, queries and builds on Rust 1.99.0. Results are unchanged; numbers are medians from alternating runs.
  
  - Rewriting a formula whose cell and range reads stay the same keeps the dependency index: changing one constant among 100,000 formulas went from 35 ms to 0.03 ms.
  - Each `LET` binding is evaluated at most once per evaluation (`LET(x, lookup, x+x+x)` 87% faster).
  - Plain value cells are read without formula and spill-error lookups, which speeds up range formulas such as `SUMPRODUCT`, `COUNTIF`, `SUMIFS` and `PERCENTILE` by 27–59%.
  - Distinct values dedupe by string-pool ID (30–90% faster), value-list filters use a per-column lookup (1,000 picks over 1,000,000 rows: 2.9 s to 28 ms), and multi-key sorts build each key once (34–38% faster).
  - The engine now builds with the pinned Rust 1.99.0 toolchain.
- c6674f9: Reduce memory allocation in formula array operations.
- d137ff0: Reduce calculation time for text, calendar, and financial formulas without changing their results.
- 7f73dc7: Reduce the time to calculate WORKDAY, UNIQUE, and SEARCH formulas.
- b771aa0: Reduce calculation work for statistical formulas without changing results.
- ddaac0d: Fix FILTER in debug builds when its input array has fewer cells than its static size bound. FILTER uses the evaluated array size for its result.
- d63ac3d: An edit that changes only formula constants keeps the dependency index, so the
  next recompute does not rebuild it for the whole workbook. Sparse, packed, and
  scalar writes now share one source-replacement module.
- 64aebd9: Release decoded lookup ranges when recalculation ends, including early returns. Lookup results do not change.
- 2dcfc2e: Reuse a decoded lookup range for every lookup against it in one recalculation.
  `VLOOKUP`, `HLOOKUP`, `XLOOKUP`, `MATCH` and `XMATCH` used to read their whole
  range per formula; they now read it once per recalculation and share the sorted
  flags, the exact-match index and the search across later lookups. Text keys
  compare without building lowercase copies on every candidate, and reductions
  (`SUM`, `AVERAGE`, `MIN`, `MAX`, `COUNT`, `COUNTA` over any number of ranges,
  plus `SUMIF(S)`, `COUNTIF(S)` and `AVERAGEIF(S)`) walk their ranges instead of
  materializing every cell first.
- 2c26d4c: Skip spill and formula metadata lookups when the metadata is empty. This reduces the time to load one million rows by 35% in the measured mixed-column workload. The default WebAssembly file grows by 718 bytes (0.09%) for this improvement.
- 11e8edd: Fix a spill that reads another spill showing the previous values. When the spill it reads is placed later in the same recalculation, the reading spill is now calculated again. Spills that read each other show #CYCLE!.
- e725d98: Support spill references such as `A1#`. A spill reference refers to the current spill of its anchor cell and follows it when the spill changes size. It returns `#REF!` when the anchor holds no spill. Row and column edits move the reference with its anchor. XLSX import and export convert it to and from `_xlfn.ANCHORARRAY`.
- 5bdff6a: Adopt the current rustfmt style and clippy-selected rewrites in the columnar store: replace `unwrap` calls after `is_some` in the paged setters, use the newer `is_multiple_of`, `as_chunks`, and `slice::from_ref` standard-library forms, and drop redundant counters and conversions.
- 99435f8: Keep painted and frozen cells resident during unrelated bulk reads. Load the same-sheet formula dependencies of frozen cells and reached merge anchors, and retain the bounded formula closure while its window is visible. Give bulk reads transient pins separate from viewport protection and caller-owned WASM `pinRange` pins.

## 0.4.0

### Minor Changes

- 41f6749: Pack visible-window numeric, kind, style, string-index, and conditional-format data into one validated transfer buffer, reducing ordinary window reads from seven output allocations to one.

### Patch Changes

- 41f6749: Reuse each visible formula entry while decoding render windows, avoiding redundant formula-map probes without changing resolved values or error precedence.

## 0.3.1

### Patch Changes

- Align the published WASM artifact with the corrected v0.3.1 release set.

## 0.3.0

### Minor Changes

- e551eb0: Expand the WASM formula engine with bounded array, criteria, date, financial, matrix, statistical, and text evaluation while preserving deterministic dependency and recomputation behavior.

## 0.2.0

### Minor Changes

- 6ed7572: Harden collaboration, persistence, paged datasource, snapshot, and spreadsheet interchange boundaries; add bounded XLSX import/export with independent producer coverage; improve large-dataset cache behavior and browser rendering; and ship complete framework, database, collaboration, interoperability, and performance showcases.
- 87fadb7: Strengthen collaboration recovery, bounded persistence and paging, snapshot resource enforcement, and framework adapter contracts.

  Replace the optional XLSX implementation with a bounded OOXML codec, broaden workbook fidelity and producer conformance, and add deterministic performance evidence.

  Ship searchable capability-owned evaluation surfaces for framework integration, database lifecycle, collaboration, interoperability, and million-row performance.
