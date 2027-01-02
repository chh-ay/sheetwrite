# @sheetwrite/formula-assist

## 0.9.0

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.9.0

## 0.8.1

### Patch Changes

- [#2036](https://github.com/chh-ay/sheetwrite/pull/2036) [`fe5e540`](https://github.com/chh-ay/sheetwrite/commit/fe5e54009699ed412aacb605996000d5f7787897) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26.15.1 is the oldest supported Node. Every earlier Node 26 has a critical flaw in `JSON.parse` ([CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability)) that lets anyone who can send JSON to a server crash it, and in some setups run code on it. Every package declares `engines: { "node": ">=26.15.1" }`, so the package manager warns on an older Node 26, and the `unsupported-runtime` message names Node 26.15.1. Upgrade servers and scripts to Node 26.15.1 or later; Bun is not affected.
- Updated dependencies: @sheetwrite/core@0.8.1

## 0.8.0

### Minor Changes

- [#2021](https://github.com/chh-ay/sheetwrite/pull/2021) [`fec02c9`](https://github.com/chh-ay/sheetwrite/commit/fec02c9517860d770ba03d137de3f1dbd401cdb3) Thanks [@chh-ay](https://github.com/chh-ay)! - Node 26, the long-term support line, is the oldest Node that Sheetwrite supports; Node 25 is past its end of life. Bun 1.4.5 is the oldest supported Bun. Every package declares `engines: { "bun": ">=1.4.5", "node": ">=26" }`, so the package manager warns on an older runtime, and the `unsupported-runtime` message names Node 26.

### Patch Changes

- [#1492](https://github.com/chh-ay/sheetwrite/pull/1492) [`2dacda5`](https://github.com/chh-ay/sheetwrite/commit/2dacda5b6ff07607b5d95fb65b688c9a3175506b) Thanks [@chh-ay](https://github.com/chh-ay)! - Internal cleanup with no behaviour change: `SheetwriteErrorCode` and `SheetwriteErrorOperation` are now derived from `SHEETWRITE_ERROR_CODES` and `SHEETWRITE_ERROR_OPERATIONS`, and formula-assist reads column letters with core's `labelToCol`.

- [#1812](https://github.com/chh-ay/sheetwrite/pull/1812) [`acefab0`](https://github.com/chh-ay/sheetwrite/commit/acefab0ce364c3ae63679034d9cbb0e703ee1b95) Thanks [@chh-ay](https://github.com/chh-ay)! - The packages are ESM only and drop the `module` field from their manifests. `exports` and `main` already point at the same ES module files, so imports don't change.

- [#1764](https://github.com/chh-ay/sheetwrite/pull/1764) [`4e89595`](https://github.com/chh-ay/sheetwrite/commit/4e8959506f7968cecbfedafb04e89da53a29b22b) Thanks [@chh-ay](https://github.com/chh-ay)! - The predictor no longer offers to close a call while its arguments are still missing just because an earlier argument is an array constant. A `,` or `;` inside `{…}` separates the array's items, not the call's arguments.
- Updated dependencies: @sheetwrite/core@0.8.0

## 0.7.4

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.4

## 0.7.3

### Patch Changes

- [#1422](https://github.com/chh-ay/sheetwrite/pull/1422) [`054fddf`](https://github.com/chh-ay/sheetwrite/commit/054fddf4b94da7686ebb25016c516d992e6a638f) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula assist no longer loses a suggestion when you type before it has finished loading. A formula typed while the predictor was still loading showed nothing until the next key; it now shows its suggestion when the predictor arrives. An edit that started while the add-on was still counting the workbook's formulas could get no suggestion at all, because the formulas counted so far outweighed the neighboring cells; the workbook's formulas now propose nothing until the count is done. A suggester whose answer changes without a key calls the new `FormulaEdit.refresh()`, and the formula bar asks `suggest` again.

- [#1401](https://github.com/chh-ay/sheetwrite/pull/1401) [`3d2c3e1`](https://github.com/chh-ay/sheetwrite/commit/3d2c3e19b8e70347706089a7487dc1829198247d) Thanks [@chh-ay](https://github.com/chh-ay)! - Doc comments now call Keyboard shortcuts a dialog, list every ribbon tab, describe `ValidationPolicy`, `ChartRange`, `ChartSeries`, `ChartView` and `Theme.accent` in plain words, and add the stylesheet import to the React examples.
- Updated dependencies: @sheetwrite/core@0.7.3

## 0.7.2

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.2

## 0.7.1

### Patch Changes

- Updated dependencies: @sheetwrite/core@0.7.1

## 0.7.0

### Patch Changes

- [#942](https://github.com/chh-ay/sheetwrite/pull/942) [`3d23569`](https://github.com/chh-ay/sheetwrite/commit/3d23569eaae2f643e45b40e60a3d5168b1d8d73d) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula assist checks a neighbouring formula for numbers of its own in time linear in its length. It used a regular expression that backtracks, so a neighbour holding a long run of digits followed by a letter could stall the formula bar at the first key of an edit. Suggestions are unchanged.

- [#975](https://github.com/chh-ay/sheetwrite/pull/975) [`54b4ff0`](https://github.com/chh-ay/sheetwrite/commit/54b4ff0141e0db400b98cdb4e6bfeaeb03466ffd) Thanks [@chh-ay](https://github.com/chh-ay)! - Formula assist also suggests from the rest of the workbook. The nearest formula in the same column, inside the same block of filled cells, is proposed even when only one side has it, and the workbook's most common formulas, counted by shape, complete what you type once one of them holds most of the formulas that fit. These two show only from 98% measured confidence. The add-on counts the formulas of visible sheets in idle time after the grid mounts, never during the page's first load, keeps the count current as cells change, and keeps it in memory only (at most 100,000 formula cells and 5,000 different formulas per workbook). On 50 whole Enron workbooks it was never tuned on, it saves 62.0% of keystrokes with 0.7% of suggestions wrong; before, it saved 50.2% with 0.6% wrong on the same formulas.

- [#832](https://github.com/chh-ay/sheetwrite/pull/832) [`95c0853`](https://github.com/chh-ay/sheetwrite/commit/95c0853bead8c1d3075292a3c24eca4967d47cf6) Thanks [@chh-ay](https://github.com/chh-ay)! - New optional package `@sheetwrite/formula-assist`. `formulaAssistAddon()` predicts the rest of the formula typed in the formula bar and shows it as dimmed text after the caret. Tab takes all of it, Ctrl+→ (also ⌥→ on macOS) takes one word, and Esc hides it until the text changes. When no suggestion shows, Tab inside a call that still lacks a required argument (the argument guide shows it) writes `,` and moves to the next argument, where Excel's Tab could only refuse the formula; everywhere else Tab is Excel's. Predictions come from the workbook alone, without network or AI: a neighbouring formula that the cells above and below, or left and right, agree on, moved to the cell; and syntax (the only function or sheet the typed letters can start, closing brackets). A suggestion shows only when the benchmark measured it right at least 90% of the time and it is clearly ahead of the next one. The add-on entry only registers itself; the predictor is a separate chunk that starts loading when the grid mounts, outside the first load of the page.
  
  Core gives add-ons `formulaSuggestions(suggester)` in their grid hook, with the `FormulaSuggester`, `FormulaSuggestionSession`, `FormulaEdit` and `FormulaSheetReads` contracts, and draws the ghost text in the formula bar. The cell editor keeps Excel's AutoComplete, and without a suggester the formula bar's keys are unchanged. `openFormulaEdit`, `shownSuggestion` and `suggestionWordEnds` in `@sheetwrite/core/testing` run a suggester without a grid.

- [#1014](https://github.com/chh-ay/sheetwrite/pull/1014) [`b737f5c`](https://github.com/chh-ay/sheetwrite/commit/b737f5c07cc55312b48b718349108fa11e6bbab1) Thanks [@chh-ay](https://github.com/chh-ay)! - The formula bar keeps a suggestion while you type it. After `=` shows `SUM(D2:D11)`, typing `S` leaves `UM(D2:D11)`, and a character that differs takes it away. While the function list is open, a new suggestion shows when it starts with what one entry inserts, and that entry becomes the selected one; before, it showed only when it was exactly that entry's text. Tab takes the suggestion while it shows; once you move to another entry of the list, Tab takes that entry, as in Excel. `shownSuggestion` in `@sheetwrite/core/testing` takes the ghost on screen as an optional fourth argument, and the `GhostOnScreen` type describes it.
- Updated dependencies: @sheetwrite/core@0.7.0
