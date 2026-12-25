---
title: Formula help
description: Formula AutoComplete, the argument guide, live errors, colored references and Explain Formula, and the analyzeFormula API that they use.
order: 100
icon: info
---

When a cell editor or the formula bar holds a formula (text that starts with `=`), the grid shows formula help:

- **Autocomplete.** As Excel's [Formula AutoComplete](https://support.microsoft.com/en-us/excel/use-formula-autocomplete), a list of what can go at the caret:
  - the functions, defined names and tables whose names start with the name at the caret. Functions are the built-in functions of the active engine and the [custom functions](/docs/features/formulas/custom-functions/) of the store; defined names are the workbook's and those of the formula's sheet. Excel sorts this list A to Z; Sheetwrite puts first the item Tab most likely saves keys with: the name typed in full, then the functions real workbooks call most often (`SUM`, `IF`, `NA`, `COUNTA`, `VLOOKUP`, …), then longer names, then A to Z. Typing `=S` and pressing Tab gives `SUM(`, not a rare function such as `SEC(`.
  - inside `Table1[`, the table's columns; after `Table1[[`, the sections `#Headers` and `#Totals`. In a cell of a table, `[` alone lists that table's columns, as in `=[Sales]`.
  - where an argument takes one of a few values, those values with Excel's words for them: `TRUE - Approximate match` and `FALSE - Exact match` for the last argument of `VLOOKUP` and `HLOOKUP`, and the values of `CELL`'s `info_type`, the `type` of `FV`, `PMT` and `PV`, `MATCH`'s `match_type`, the `order` of `RANK`, `RANK.AVG` and `RANK.EQ`, `SUBTOTAL`'s `function_num`, and the `match_mode` and `search_mode` of `XLOOKUP` and `XMATCH`. The list closes once the argument holds a whole value.
- **Argument guide.** The signature of the function around the caret with Excel's argument names, for example `ROUND(number, num_digits)` or `SUM(number1, [number2], …)`, with the current argument in bold, and the function's description.
- **Live errors.** Syntax errors, unknown function names and wrong argument counts are underlined in the text, and the guide shows the first one. The syntax check is the parser of the active engine, so formula help marks exactly the formulas that the engine rejects. An error that only says the formula is not finished, such as a missing `)`, waits while the caret is at the end of the text. Enter never stores a formula with a syntax error; see [A formula with a problem](/docs/features/grid/editing-and-clipboard/#a-formula-with-a-problem).
- **Fixes.** When the first error has one clear fix, a button under it offers the fix, and a click or **Tab** applies it while the edit stays open:
  - **Add the missing )** for a formula that ends before its parentheses close;
  - **Remove the extra )** for a `)` that closes nothing;
  - **Did you mean SUM?** for an unknown function within two edits of a known one, such as `SUMM`;
  - **Write [It''s]** for a table column whose name needs a `'` in a formula, such as `Sales[It's]`;
  - **Did you mean SalesUnits?** for a name that no defined name or table has but one comes within two edits of. Such a name is marked as an error too, because the cell would show `#NAME?`. A formula with `LET` or `LAMBDA` gets no name fixes, because it names its own values.

  Excel offers a correction only after Enter, as a yes or no question about the whole formula. Here the fix shows while you type, says in words what it changes, and changes only the marked text. Without a fix to offer, Tab commits and moves right, as in Excel.
- **Colored references.** Each reference gets a color in the text, and its range on the grid gets a fill in the same color. Equal references share one color.
- **Result preview.** When you stop typing for a moment and the formula has no problem and does not end in a name you are still typing (such as `=AVER` while the list offers AVERAGE), as in Excel, a line under the guide shows its result, such as `= 0.99`, or the first value and size of an array, such as `= 5 … (2 × 3 array)`.

## Result preview

The preview evaluates the formula as if it were in the cell you are editing, so `ROW()` and relative references read that cell. It does not change the workbook: referenced formulas give their current results, nothing recalculates, and no undo step or change event follows.

- Functions that only read are previewed, the volatile ones too, such as `TODAY`, `NOW`, `OFFSET`, `INDIRECT` and `INFO`. `CELL` is previewed as well.
- `RAND`, `RANDBETWEEN`, `RANDARRAY` and [custom functions](/docs/features/formulas/custom-functions/) are never run for a preview, even in a branch that would not be chosen. The line says that the formula has no preview.
- A formula that reads more than 1,000,000 cells in fast range scans or 50,000 cells one by one, builds an array of more than 10,000 cells, makes more than 50,000 `LAMBDA` calls or builds and reads more than about 1 MB of text in total has no preview. The cell still calculates it in full when you commit.
- A formula that reads cells that are not loaded yet shows that the preview waits for them.

Host editors read the same result with `previewFormula(store, cell, text)` from `@sheetwrite/core/functions`.

```ts prelude="core" partial="requires an initialized grid" title="Preview a formula in D1"
import { previewFormula } from "@sheetwrite/core/functions";

const preview = previewFormula(grid.store, { sheet: grid.getActiveSheet(), row: 0, col: 3 }, "=SUM(A1:A3)");
if (preview.status === "value") console.log(preview.value);
```

The result is `{ status: "value", value }`, `{ status: "array", rows, cols, first }` or `{ status: "unavailable", reason }`, where `reason` is `"unsafe-function"`, `"cost-limit"`, `"loading"` or `"syntax"`. A value is a number, text, `true` or `false`, `null` for an empty result, or `{ error: "#DIV/0!" }`.

`previewFormula` throws a `SheetwriteError` with code `invalid-argument` when the store is not a `SheetwriteStore` or the row or column is not a whole number from 0, and with code `not-found` when the workbook has no such sheet.

The rest of formula help does not calculate. It reads the text and the function metadata only.

## Styles

Formula help needs `@sheetwrite/core/styles/formula-help.css`. The Explain Formula panel needs `@sheetwrite/core/styles/panels.css`. `@sheetwrite/core/styles.css` includes every part; see [Stylesheet parts](/docs/features/formatting/styles/#stylesheet-parts).

## Keys

**Alt+Enter** inserts a line break at the caret (or replaces selected text), even while the function list is open. The cell editor and formula bar grow to show up to eight lines; longer formulas scroll. Lines do not wrap. Autocomplete, argument guidance and reference colors follow the caret across lines. Plain Enter still accepts a completion or commits the edit.

While the list is open:

| Key | Action |
| --- | --- |
| Arrow Down, Arrow Up | Move through the list. The list wraps at both ends. |
| Enter, Tab | Replace the text at the caret with the selected item. A function also types `(`. As in Excel, a table reference's `]` is yours to type. |
| Escape | Close the list. The list stays closed until the text changes. |

While the list is closed, the keys do what the editor does: Enter commits, Tab moves, and Escape cancels the edit. The one exception is Tab while the guide offers a fix: it applies the fix. A click on a list item picks it.

## Accessibility

- The editor field has `aria-autocomplete="list"`, `aria-controls` names the list, and `aria-activedescendant` names the selected item. Both editors are multi-line text fields (`aria-multiline="true"`), without a combobox role.
- The list is an ARIA listbox named "Formula AutoComplete", with one option per item. Each option's `data-kind` is `function`, `name`, `table`, `column` or `choice`.
- The argument guide is a polite live region (`role="status"`) and describes the field (`aria-describedby`), with the result preview. The preview is not a live region, because it changes as you type. A screen reader reads the guide when the function, the argument or the first error changes.
- The field has `aria-invalid="true"` while it shows an error.

## Explain Formula

**Formulas › Formula Auditing › Explain Formula** opens a side panel for the formula in the focus cell. Explain Formula is Sheetwrite's own command; Excel's nearest is Evaluate Formula. The panel shows:

- the formula, with each reference in its color;
- each function call, with its signature, its description and the text of each argument;
- each distinct reference, with its size and its sheet;
- the problems that formula help finds.

The panel follows the selection and the edits. The text comes from the function metadata; the panel does not calculate.

## Loading

Formula help is not in the grid's first download. The cell editor and the formula bar load it, with the function table, on the first edit of a formula. The Explain Formula panel loads when it first opens. A grid that never edits a formula never downloads them.

## analyzeFormula

Host editors can use the same analysis. Import `analyzeFormula` from `@sheetwrite/core/functions`, and give it the text, the caret offset, the list from [`listFunctions`](/docs/features/formulas/custom-functions/#function-metadata) and, to list them too, the defined names and tables as `{ names, tables, cellTable? }`: `names` holds the defined names, `tables` each table's `name` and `columns`, and `cellTable` the name of the table that holds the formula's cell. The tokens and the syntax error come from the engine, so call it when a grid is there, or after `await initSheetwrite()`.

```ts prelude="core" partial="requires an initialized grid" title="Read the argument at the caret"
import { analyzeFormula, listFunctions } from "@sheetwrite/core/functions";

const functions = await listFunctions(grid.store);
const text = "=ROUND(A1, ";
const analysis = analyzeFormula(text, text.length, functions);

console.log(analysis.call?.name); // "ROUND"
console.log(analysis.call?.argument?.name); // "num_digits"
```

The result has these fields. Every `from` and `to` is a UTF-16 offset into the text.

| Field | Contents |
| --- | --- |
| `tokens` | Each token with its kind (`number`, `string`, `function`, `reference`, `operator` and so on), for syntax colors. |
| `references` | Each cell, range, whole-column or whole-row reference: its sheet name as written (or `null` for the formula's own sheet), its 0-based `start` and `end`, and a `colorIndex` that equal references share. |
| `call` | The innermost function call around the caret: its name, the 0-based `argumentIndex`, and the metadata of the function and of the argument. `null` outside every call. |
| `completion` | The items that complete the text at the caret, in list order, and the span a chosen item replaces. Each item has a `kind` (`function`, `name`, `table`, `column` or `choice`), the `name` the list shows, the `insert` text, a `description`, and for a function its metadata. `null` when nothing completes. |
| `diagnostics` | Each problem with its span and message: the first syntax error that the engine's parser finds, then each unknown function name and each wrong argument count. `incomplete` marks a problem at the end of an unfinished formula. |

Commas inside strings, array constants such as `{1, 2}` and union groups such as `(A1, B1)` do not count as argument separators. A repeating argument, such as the numbers of `SUM`, takes every later position. The argument count of a call is checked only after its `)`. With an empty function list, `completion` is `null` and no name is reported as unknown.

The engine packages export the two reads that `analyzeFormula` uses: `formulaTokens(text)` returns four numbers per token (kind, start offset, end offset, and 1 when whitespace comes before the token), and `checkFormulaSyntax(text)` returns the first syntax error, or `undefined`.

## Limits

- Reference colors repeat after six distinct references.
- A reference to a sheet that the workbook does not have gets a color in the text but no fill on the grid.
