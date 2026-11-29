# @sheetwrite/formulas

The full Sheetwrite Rust/WASM engine. This package builds the same store and loader API as `@sheetwrite/wasm`, with the `analysis` feature enabled. The default engine stays unchanged. Install this package only when your app needs the full formula engine.

The full engine adds these function families:

| Family | Examples |
| --- | --- |
| Distributions | `NORM.DIST`, `T.INV.2T`, `CHISQ.DIST.RT`, `BINOM.DIST`, `GAMMA.INV` |
| Excel 2007 compatibility | `STDEV`, `VAR`, `NORMDIST`, `TDIST`, `TTEST` |
| Descriptive statistics | `TRIMMEAN`, `PERCENTILE.EXC`, `RANK.AVG`, `SKEW`, `FORECAST.LINEAR` |
| Regression | `LINEST`, `LOGEST`, `TREND`, `GROWTH`, `FREQUENCY`, `MODE.MULT` |
| Finance | `XIRR`, `XNPV`, `MIRR`, `NPER`, `CUMIPMT` |
| Securities | `PRICE`, `YIELD`, `ACCRINT`, `COUPNCD`, `DURATION`, `TBILLPRICE` |
| Dates | `NETWORKDAYS.INTL`, `WORKDAY.INTL`, `DATEDIF`, `ISOWEEKNUM` |
| Text and regex | `TEXTSPLIT`, `TEXTBEFORE`, `TEXTAFTER`, `REGEXEXTRACT`, `REGEXREPLACE` |
| Database | `DSUM`, `DAVERAGE`, `DCOUNT`, `DGET` |
| Math and matrices | `AGGREGATE`, `MMULT`, `MINVERSE`, `MDETERM`, `SUMSQ` |
| Unit conversion | `CONVERT` |
| Bessel functions | `BESSELJ`, `BESSELY`, `BESSELI`, `BESSELK` |
| Complex numbers | `COMPLEX`, `IMSUM`, `IMPRODUCT`, `IMABS`, `IMEXP`, `IMSQRT` |
| Engineering | `DEC2HEX`, `HEX2DEC`, `BITAND`, `BITLSHIFT`, `ERF`, `GESTEP` |
| Pivot data | `GETPIVOTDATA` |
| Reshaping | `SORTBY`, `HSTACK`, `VSTACK`, `TOCOL`, `WRAPROWS`, `EXPAND` |
| LAMBDA | `LAMBDA`, `MAP`, `REDUCE`, `SCAN`, `BYROW`, `MAKEARRAY` |
| Grouping | `GROUPBY`, `PIVOTBY`, `PERCENTOF` |

The [engine choice page](https://www.sheetwrite.dev/docs/start/choose-an-engine/) describes the limits, and the [formula function contract](https://www.sheetwrite.dev/docs/reference/formula-functions/) lists every function with its build. The [analysis formulas guide](https://www.sheetwrite.dev/docs/features/formulas/analysis-formulas/) shows each family with examples, and the [formula analysis showcase](https://www.sheetwrite.dev/showcases/formulas/) runs thirteen panels of them live.

## New in 0.7.2

- **Plain-value engine calls.** `setSparseCells`, `setBlockCells` and `setColumnBlockCells` write cells with one string per cell, and `formulasToXlsx`, `formulasFromXlsx` and `arrayFormulaIndices` take a list of formulas. They build the packed buffers the raw `CellStore` methods and formula functions take, which stay as the low-level transport. See [Call the engine directly](https://www.sheetwrite.dev/docs/start/choose-an-engine/#call-the-engine-directly).

## New in 0.7.0

- **Data model, measures and dashboards.** Pivots over related tables, measures with `CALCULATE` and `ALL`, PivotCharts and KPI cards compute in the full engine. With the default engine, a dashboard item says that it needs the full engine. See [Data model](https://www.sheetwrite.dev/docs/features/analysis/data-model/) and [Dashboards](https://www.sheetwrite.dev/docs/features/analysis/dashboards/).
- **Named `LAMBDA` functions.** A defined name can hold a `LAMBDA`, and cells call it by name, recursion included. The default engine stores these names but returns `#NAME?` for a call.
- **New functions.** Excel's engineering, complex number and Bessel functions, `CONVERT`, the remaining financial functions, the Excel 2007 statistics, the byte-width text functions and `GETPIVOTDATA`. The full engine also has every 0.7.0 function of `@sheetwrite/wasm`. See [Excel function coverage](https://www.sheetwrite.dev/docs/reference/excel-function-coverage/).
- **Removed bindings.** The same engine bindings as in `@sheetwrite/wasm` are removed. See [Direct engine calls](https://www.sheetwrite.dev/docs/start/upgrade-to-0-7-0/#direct-engine-calls).

## New in 0.6.0

The full engine has every 0.6.0 engine feature of `@sheetwrite/wasm`:

- volatile recalculation after each cell-changing transaction, and the new `RAND`, `RANDBETWEEN`, `FORMULATEXT`, `ISFORMULA`, `HYPERLINK` and `CELL` functions ([Volatile functions](https://www.sheetwrite.dev/docs/features/formulas/volatile-functions/))
- volatile, reference-valued `OFFSET` and `INDIRECT` ([OFFSET and INDIRECT](https://www.sheetwrite.dev/docs/features/formulas/offset-and-indirect/))
- intersection, union and 3-D references, `AREAS`, and the optional `INDEX` argument `area_num` ([Operators](https://www.sheetwrite.dev/docs/features/formulas/operators/))
- opt-in iterative calculation for circular references; multi-cell spills inside a cycle still return `#CYCLE!` ([Iterative calculation](https://www.sheetwrite.dev/docs/features/formulas/iterative-calculation/))

## Reshaping functions

`TOCOL`, `TOROW`, `WRAPROWS`, `WRAPCOLS`, `EXPAND`, `HSTACK`, and `VSTACK` return spill arrays. They support scan order, blank and error filtering, and padding. Missing padding values default to `#N/A`.

## Select the engine

```ts
import { initSheetwrite } from "@sheetwrite/core";
import * as formulas from "@sheetwrite/formulas";

await initSheetwrite({ engine: formulas });
```

Select the engine before you create a grid or store. Engine selection is an app-level choice, not a formula plug-in. You can pass a custom module source as the first argument to `initSheetwrite`.

## Direct loader use

```ts
import { load, CellStore } from "@sheetwrite/formulas";

await load();
const store = new CellStore();
```

The package exports the generated engine API, `load(source?)`, and `isLoaded()`, and the plain-value functions of [Call the engine directly](https://www.sheetwrite.dev/docs/start/choose-an-engine/#call-the-engine-directly). The browser loader has no Node imports. The Node loader reads the binary next to the package. Concurrent same-source calls share initialization. Conflicting concurrent sources reject. Failed initialization can be retried. After success, a different source warns and does not replace the engine.

`@sheetwrite/formulas/wasm` exports the raw binary for custom asset handling. Normal apps should use zero-argument loading.

## Database and math functions

The full engine includes database functions with header-based fields and criteria tables. Criteria columns use AND. Criteria rows use OR. Text criteria are case-insensitive and support `*`, `?`, and `~`. Criteria cells can contain formulas that return comparison values. Custom formula predicates under headers that are not database fields are not supported.

The full engine also includes more math functions and matrix functions. `MMULT`, `MINVERSE`, and `MUNIT` return spill arrays and use the engine's shape, memory, and work limits. `MDETERM` returns a scalar.

`AGGREGATE` supports reference-form and array-form operations and all eight options. As in Excel, options 1, 3, 5, and 7 skip hidden rows: the rows that a filter hides, the rows that you hide, and the rows of a collapsed row group. When you use the engine without `@sheetwrite/core`, set the hidden rows of a sheet with `CellStore.setHiddenRows`.

## LAMBDA helpers

The full engine supports `LAMBDA`, `MAP`, `REDUCE`, `SCAN`, `BYROW`, `BYCOL`, `MAKEARRAY`, and `ISOMITTED`.

```text
=LAMBDA(x,x+1)(2)
=LET(increment,LAMBDA(x,x+1),MAP(A1:A3,increment))
=MAKEARRAY(3,3,LAMBDA(row,col,row*col))
```

Parameters use lexical scope. `LET` can bind a function. Omitted arguments are distinct from supplied blank cells. A function left uncalled in a cell returns `#CALC!`. Wrong parameter counts return `#VALUE!`. Helper results must be single values, not nested arrays.

Calls have a depth limit of 64 and a work limit of 2,000,000 units per outer helper evaluation. The existing matrix shape, byte, and spill limits also apply. A limit violation returns `#NUM!`.

Named ranges and defined-name formulas are available. A named `LAMBDA` can call itself; recursion stops after 64 nested calls with `#NUM!`.

The implementation uses full-engine-only parser postfix calls, lexical name resolution, `LET` capture, and transient matrix parameter values. These shared Rust changes are behind `analysis`. The family registry validator accepts scoped module visibility so the parser and evaluator can use the family hooks.

## Group and pivot summaries

The full engine includes `GROUPBY`, `PIVOTBY`, and `PERCENTOF`. Group and pivot summaries accept a single eta-reduced built-in function, such as `SUM`, or a `LAMBDA` with one or two parameters. Vectors of functions are not supported because function values are not stored in cell arrays.

Row and column fields can have multiple columns. The functions support headers, filters, grand totals, subtotals, and field or value sorting. Keys use the engine's case-insensitive comparison. `PIVOTBY` supports all five `relative_to` codes for two-parameter functions. `PERCENTOF` divides the sum of a subset by the sum of its total set.

Grouping, aggregation, and output use the existing spill and work limits. Too much work or an oversized result returns `#NUM!`. An empty filtered result returns `#CALC!`.

## Pivot tables

Pivot tables are separate from the `PIVOTBY` formula. The full engine
exports `setPivots`, `pivotStatus`, and `pivotFields` for core's bulk pivot
interface. The cache shares key and aggregation rules with `PIVOTBY`; it supports
SUM, COUNT, AVERAGE, MIN, MAX, COUNTA, and DISTINCTCOUNT. A source-cell edit updates
its old and new groups, not the whole source. With unchanged axes, only affected
output groups are evaluated and written.

Output uses the normal spill ownership rules, but does not create formula
sources. A blocker or colliding pivot anchor reports `#SPILL!`; clearing the
blocker or separating the anchors retries output. A pivot is limited to 100,000
axis groups and 1,000,000 output cells; a larger result reports `#NUM!`.
The memory statistics include the cache. Engine memory transfer does not save
the cache: core resends definitions and the replacement engine rebuilds them.

## Contributors

The Rust source is in `../wasm`. Do not add a second Rust crate here. The JavaScript loaders (`loader*.mjs`) are in `../wasm` too: the build copies them here, so edit them there and rebuild this package. `loader.d.ts` stays here because the full engine's types and examples differ from the default engine's.

Keep family kernels small. Use `analysis::sorted_positions` for stable sorts so Wasm shares one sort implementation. Move owned cell values when a local matrix is no longer needed. Keep the order of floating-point sums unchanged. Compare heavy-case timings and both engine sizes when you change a kernel.

From this directory, build the full engine with:

```sh
bun run build
```

This runs `wasm-pack` against `../wasm` with `--features analysis` and writes this package's `pkg` directory. From the workspace root, use `bun run build:formulas` or `bun run build:packages`.

Package tests use the real built engine. Build the packages first, then run:

```sh
bun test packages/formulas/test
```

### Add a function family

A family is one Rust file that owns a group of functions. Only the full engine contains it: the code is behind the `analysis` Cargo feature, so the default `@sheetwrite/wasm` binary does not change. All paths below are relative to the repository root.

1. Create `packages/wasm/src/eval/analysis/<family>.rs`. It must export a names table:

   ```rust
   pub(crate) const NAMES: &[&str] = &["DAVERAGE", "DCOUNT", "DCOUNTA", "DSUM"];
   ```

   Write each name and alias in ASCII uppercase. Sort the table in byte order (`"F.INV"` comes before `"FISHER"`, and `"DCOUNT"` before `"DCOUNTA"`). Do not use a name that the default engine already has, or a name that another family owns.

2. Register the family in `packages/wasm/src/eval/analysis/mod.rs`. Add `mod <family>;` and one entry in `FAMILIES`:

   ```rust
   Family {
       names: <family>::NAMES,
       reference_cells: &[],
       evaluate: Some(<family>::evaluate),
       evaluate_ast: None,
       array: None,
   },
   ```

   `reference_cells` lists the names whose single-cell arguments are references, like `SUM(A1)`: text and logical values in that cell are ignored instead of converted. Use it for functions that take a list of numbers, such as `SKEW` or `DEVSQ`. Leave it empty for functions whose arguments are single values, such as the distributions.

   These are the only shared lines that you change. Do not edit `calc/functions.rs`, `eval/mod.rs`, `eval/functions.rs`, or `eval/array.rs`. Name lookup, `functionNames()`, formula assist, and dispatch already read `FAMILIES`.

3. Select the hooks. Use `None` for a hook that the family does not need. The types are in `analysis/mod.rs`:

   ```rust
   type ScalarEvaluator = fn(&str, &FuncAccumulator) -> EvalResult;

   type AstEvaluator = fn(
       &CellStore,
       &str,                               // registered name
       &[Ast],                             // arguments, not evaluated
       usize,                              // formula sheet
       &HashSet<AbsCellKey>,               // affected
       &mut HashMap<AbsCellKey, EvalResult>, // memo
       &mut HashSet<AbsCellKey>,           // visiting
       usize,                              // depth
   ) -> EvalResult;

   type MatrixEvaluator = fn(/* same arguments as AstEvaluator */) -> Result<EvalMatrix, FormulaError>;
   type ShapeEvaluator = fn(&CellStore, &str, &[Ast], usize) -> Result<(usize, usize, usize), FormulaError>;
   type BoundEvaluator = fn(&CellStore, &str, &[Ast], usize) -> Result<usize, FormulaError>;

   struct ArrayHooks {
       produces_array: fn(&str, &[Ast]) -> bool,
       shape: ShapeEvaluator,   // (rows, columns, cells), used by matrix_shape
       bound: BoundEvaluator,   // upper bound of cells, used by dynamic_array_bound
       evaluate: MatrixEvaluator,
   }
   ```

   - `evaluate` (scalar): use it when each argument is one value or a range of values. The engine evaluates and coerces the arguments first. Read single values with `require_arity`, `number_arg`, and `bool_arg`, and the numbers of a range with `numeric_entries`, all from `eval/functions.rs`. `analysis/distributions.rs` (single values) and `analysis/descriptive.rs` (ranges and value pairs) are the examples.
   - `evaluate_ast`: use it when a function must see the arguments before coercion, for example a range with its shape, a criteria table, or an argument that the function evaluates only on some paths. Evaluate an argument with `store.eval_ast(argument, sheet, affected, memo, visiting, depth + 1)`.
   - `array`: use it when a function returns a matrix that spills. `produces_array` tells the engine that a call returns an array. `shape` and `bound` must agree with the matrix that `evaluate` returns.

   For a call, the engine tries the array hooks first (when `produces_array` returns true), then `evaluate_ast`, then `evaluate`. Array hooks must use the same shape, byte, work, and spill limits as the built-in arrays in `eval/array.rs` and `eval/matrix.rs`, for example `EvalMatrix::validate_shape`. Do not bypass these limits.

4. Add tests in a `#[cfg(test)] mod tests` block in the family file. Compare results with published reference values and put the source URL in a comment. Include the error cases from the function documentation. Run both feature sets from `packages/wasm`:

   ```sh
   cargo test
   cargo test --features analysis
   ```

5. Add each function to `test/conformance/formula-contract.inventory.json` with `"builds": ["@sheetwrite/formulas"]` and its signature, semantics, dialect, and implementation profiles, then run:

   ```sh
   bun test scripts/formula-contract.test.ts
   ```

   The core build regenerates the function table in `packages/core/src/generated/`, and the docs build regenerates the formula reference pages; neither is committed. The compatibility test set is generated from the inventory when it runs, and the contract test derives its counts from the inventory, so nothing else needs updating. The contract test fails if a `NAMES` spelling is not in the inventory, if a family file is not registered in `mod.rs`, or if the full engine reports names that the inventory does not list.

6. Build both engines and confirm that the default `packages/wasm/pkg/sheetwrite_wasm_bg.wasm` did not change size.
