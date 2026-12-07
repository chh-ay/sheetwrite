# Excel checks

Some behavior can only be confirmed in desktop Excel: sorting, data models, saved queries, number formats, external links, measures, dashboards, charts, the status bar, formula coercion that Microsoft's function pages leave open, and more. Each check here gives the input file, the steps and the expected results. Sheetwrite wrote every input file; none of them was saved by Excel. `scripts/excel-check-fixtures.ts` writes the input files that live under `test/fixtures/excel-checks` with the full engine, through the same XLSX export a user runs. Run the checks in one sitting with Microsoft 365 Excel for Windows or Mac, en-US locale.

For each check, save the result file under the name the check gives and attach it to its issue in a comment. A test then compares the file with Sheetwrite's result. When a result differs from the expected one, also write down what Excel showed.

`bun run docs:generate` writes the list of checks to [`INDEX.md`](INDEX.md) in this folder: each check's title, slug, old number, issue, input file and result to attach. The index is built, not committed.

## Adding a check

A pull request that relies on behavior only Excel can confirm adds a check here instead of claiming Excel verification.

1. Pick a slug: lowercase words joined by hyphens, at most 31 characters, such as `pivot-default-style`. The slug is the check's name everywhere: its file, its sheet in the checks workbook, and every reference to it. Never rename a slug or reuse one.
2. Add `<slug>.md` to this folder. It starts with this front matter, each value a JSON string:

   ```yaml
   ---
   id: pivot-default-style
   issue: "#1462"
   input: "none; type the values into a new workbook"
   result: "none; record what Excel shows"
   ---
   ```

   Then a `# ` title, and the steps and expected results.
3. Refer to the check by its slug, linking its file: [`sort-order`](sort-order.md).

Checks that were numbered on the old single page keep that number as `alias` in their front matter, so a reference such as "Excel check 10" still finds its check: the index lists the old numbers. New checks have no number.

`bun run docs:check` rejects a check file whose front matter is incomplete, whose `id` is not its file name, or whose old number another check has too.

## All checks in one workbook

`bun scripts/excel-checks-workbook.ts` writes `excel-checks-0.8.0.xlsx` with the full engine, through the same export. It has a Start sheet and one sheet per check, named by the check's slug, plus #605's GROUPBY blank keys, whether a spilling formula Sheetwrite wrote still spills in Excel, and what a formula that reads an empty cell holds: the cell, a spilled element over an empty cell, and COUNT, ISBLANK and COUNTBLANK of the formula cell. Each sheet holds its steps (at most five, and none where Excel computes the answer when the file opens), its inputs, and a results block: what is compared, Sheetwrite's answer, an "Excel shows" formula, and "Same?". Sheetwrite's answer is its own value of the same formula after Sheetwrite did the same steps. A check the workbook cannot set up, because it needs its own input file, Sheetwrite's UI or a showcase download, gets a sheet with the check's text and a cell for the answer (yes, no or skipped) and one for notes; the Start sheet shows that answer.

A check done by hand that starts by typing values into a new workbook gets a data sheet right after its own, named `<slug>~` and linked from it, holding those values at the cells the steps name (`scripts/excel-checks/check-data.ts`). The steps go on there, or, where they need a new workbook's defaults or save the file, in a copy the person makes with the tab's **Move or Copy…** into a new book. A check that starts from a workbook exported from Sheetwrite opens a file the script writes beside the workbook, under `inputs/` (`scripts/excel-checks/inputs.ts`).

Open the file in Excel, do the steps, save it as `excel-checks-0.8.0-excel.xlsx` and attach it to the release tracker. `bun scripts/excel-checks-read.ts excel-checks-0.8.0-excel.xlsx` then prints Sheetwrite's answer against Excel's for each check, and the answer and notes of each check done by hand. It also compares the sort state, data model, links, query and charts Excel saved with the ones Sheetwrite writes, and imports the saved file with Sheetwrite where a check says what the import must keep.

The workbook leaves out the steps that need a second file or a reopened workbook: the look at the Power Query editor and the reopen in [`query-refresh`](query-refresh.md), the update from `Budget.xlsx` in [`external-links`](external-links.md) (steps 5 to 7), and the PivotChart Refresh in [`chart-levels`](chart-levels.md). [`model-relationships`](model-relationships.md) needs Excel for Windows.
