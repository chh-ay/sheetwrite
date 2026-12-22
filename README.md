<p align="center">
  <img src="docs/public/favicon.svg" width="72" height="72" alt="Sheetwrite">
</p>

<h1 align="center">Sheetwrite</h1>

<p align="center">
  A spreadsheet for your web app: Excel's formulas, files and analysis, in a canvas grid over a
  Rust/WASM engine.
</p>

<p align="center">
  <a href="https://www.sheetwrite.dev/docs/">Docs</a> ·
  <a href="https://www.sheetwrite.dev/showcases/">Showcases</a> ·
  <a href="https://www.sheetwrite.dev/docs/releases/">Releases</a> ·
  <a href="https://www.sheetwrite.dev/docs/performance/">Performance</a>
</p>

<p align="center">
  <a href="https://github.com/chh-ay/sheetwrite/actions/workflows/ci.yml?query=branch%3Adevelop"><img src="https://github.com/chh-ay/sheetwrite/actions/workflows/ci.yml/badge.svg?branch=develop" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="MIT licence"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/readme/preview-dark.webp">
    <img src=".github/readme/preview-light.webp" width="900" alt="Sheetwrite running a workbook: the ribbon, a PivotTable of revenue by month and region, its PivotChart and a slicer.">
  </picture>
</p>

Sheetwrite is a spreadsheet, not a data grid with formulas added on. Its engine computes Excel's
functions and is checked against Excel itself, it opens and saves real Excel workbooks with their
pivots, data model and charts, and it stays fast on a million rows. It is for apps whose users
think in spreadsheets: finance and planning tools, reporting, operations back offices, and any
product whose users send Excel workbooks back and forth. React, Vue, Svelte or plain JavaScript,
in the browser or headless on a server, under the MIT licence.

## What sets it apart

### 🎯 An engine verified against Excel

- **503 functions** in one Rust/WASM engine, each family loaded the first time a formula needs it.
  - [Function reference](https://www.sheetwrite.dev/docs/reference/formula-functions/)
- **6,322 results checked in Excel desktop**: 6,136 match exactly, 63 differ only in the last
  digits (at most 4 units in the last place) and 123 differ; each difference is listed in
  [Spreadsheet interoperability](https://www.sheetwrite.dev/showcases/interoperability/#vault).
- **Excel's formula language**: the range operator between any references, trim references, unions,
  intersections and 3-D references.
  - [Operators](https://www.sheetwrite.dev/docs/features/formulas/operators/)
- **Dynamic arrays and LAMBDA**: spills, spill references, and your own functions with `LAMBDA`,
  `MAP`, `REDUCE`, `SCAN` and `BYROW`.
  - [Dynamic arrays](https://www.sheetwrite.dev/docs/features/formulas/dynamic-arrays-and-spills/)
  - [LAMBDA](https://www.sheetwrite.dev/docs/features/formulas/analysis-formulas/#your-own-functions-lambda-map-reduce-scan-byrow)

### 📄 Excel files, round trip

- **XLSX import and export** with styles, number formats, tables, names, validation, notes and
  hyperlinks.
  - [Import](https://www.sheetwrite.dev/docs/import-export/xlsx-import/)
  - [Export](https://www.sheetwrite.dev/docs/import-export/xlsx-export/)
- **Conditional formats, PivotTables and charts** written so that Excel opens them as its own.
  - [Conditional formats](https://www.sheetwrite.dev/docs/features/formatting/conditional-formats/#xlsx-import-and-export)
  - [PivotTables](https://www.sheetwrite.dev/docs/features/analysis/pivot-tables/#xlsx-saves)
  - [Charts](https://www.sheetwrite.dev/docs/features/analysis/charts/#charts-in-xlsx-files)
- **The Power Pivot Data Model and Power Query** in both directions.
  - [Data model](https://www.sheetwrite.dev/docs/features/analysis/data-model/#xlsx-files)
  - [Power Query](https://www.sheetwrite.dev/docs/features/data/data-operations/#power-query-in-xlsx)
- **What it doesn't model is kept**, such as Excel's own slicers and query tables, and written back
  on save; anything dropped comes with a warning.
  - [Kept parts](https://www.sheetwrite.dev/docs/import-export/kept-parts-and-round-trips/)
- **CSV and TSV**, with an option that keeps text from running as a formula in a spreadsheet app.
  - [CSV and TSV](https://www.sheetwrite.dev/docs/import-export/csv-and-tsv/)

### 📊 Analysis

- **PivotTables** with Show Values As, grouping, calculated fields and Excel's report layouts.
  - [PivotTables](https://www.sheetwrite.dev/docs/features/analysis/pivot-tables/)
- **DAX measures** over related tables, with calculated columns and hierarchies.
  - [Data model](https://www.sheetwrite.dev/docs/features/analysis/data-model/#measures)
- **Charts**: column, bar, line, area, pie, scatter, radar and combo, stacked or not.
  - [Charts](https://www.sheetwrite.dev/docs/features/analysis/charts/)
- **Slicers, timelines and dashboards**.
  - [Slicers and timelines](https://www.sheetwrite.dev/docs/features/analysis/pivot-tables/#slicers-and-timelines)
  - [Dashboards](https://www.sheetwrite.dev/docs/features/analysis/dashboards/)

### ⚡ Scale

- **A canvas grid over a columnar engine**: it draws only the cells in view, sheets go to 1,048,576
  rows as Excel's do, and a paged datasource streams a million rows.
  - [Datasources](https://www.sheetwrite.dev/docs/features/data/datasources/)
  - [Render performance](https://www.sheetwrite.dev/docs/performance/render/)
- **Find as you type** in under 55 ms a keystroke for words across 10 million cells.
  - [Search](https://www.sheetwrite.dev/docs/features/grid/search/)
- **Rendering in a Web Worker**, off the page's main thread.
  - [Worker rendering](https://www.sheetwrite.dev/docs/features/worker-rendering/)

### 🤝 Collaboration and history

- **Live collaboration** with presence and comments, ordered and acknowledged writes, and conflict
  reload.
  - [Collaboration](https://www.sheetwrite.dev/docs/features/collaboration/)
- **Version history**: named versions to compare and restore.
  - [Version archives](https://www.sheetwrite.dev/docs/features/data/persistence/#opt-in-version-archives)

### 🌍 Runs anywhere

- **Browsers**: Chrome 140, Edge 140, Firefox 133, Safari 18.2 or later.
  - [Supported browsers](https://www.sheetwrite.dev/docs/start/installation/#supported-browsers)
- **Headless in Node, Deno, Bun and Cloudflare Workers**, from the engine's compiled modules.
  - [The whole engine compiled](https://www.sheetwrite.dev/docs/start/installation/#the-whole-engine-compiled)
- **One-file Bun executables** with `bun build --compile`, the engine embedded.
  - [Package a Bun app](https://www.sheetwrite.dev/docs/start/installation/#package-a-bun-app-as-one-executable)
- **React, Vue, Svelte and plain JavaScript**.
  - [Frameworks](https://www.sheetwrite.dev/docs/frameworks/)
- **MIT licence**.
  - [LICENSE](LICENSE)

## Everything else you expect

- Editing with the formula bar, AutoComplete, Paste Special, the fill handle, and undo and redo.
  - [Editing and clipboard](https://www.sheetwrite.dev/docs/features/grid/editing-and-clipboard/)
- The ribbon with KeyTips, a toolbar, the context menu and keyboard shortcuts you can rebind.
  - [Ribbon](https://www.sheetwrite.dev/docs/features/grid/toolbar-and-ribbon/)
  - [Context menu](https://www.sheetwrite.dev/docs/features/grid/context-menu/)
  - [Shortcuts](https://www.sheetwrite.dev/docs/features/grid/keyboard-shortcuts/)
- Sort, AutoFilter and custom lists.
  - [Sort](https://www.sheetwrite.dev/docs/features/data/data-operations/#sort-cells-in-place)
  - [AutoFilter](https://www.sheetwrite.dev/docs/features/data/autofilter/)
- Find & Replace.
  - [Search](https://www.sheetwrite.dev/docs/features/grid/search/)
- Number formats, fonts and alignment, and table styles.
  - [Number formats](https://www.sheetwrite.dev/docs/features/formatting/number-formats/)
  - [Fonts and alignment](https://www.sheetwrite.dev/docs/features/formatting/fonts-and-alignment/)
  - [Table styles](https://www.sheetwrite.dev/docs/features/formatting/table-styles/)
- Merged cells, resizing and fill.
  - [Resize, merge and fill](https://www.sheetwrite.dev/docs/features/grid/resize-merge-and-fill/)
- Frozen panes, zoom, hidden rows and columns, and row groups.
  - [Frozen panes](https://www.sheetwrite.dev/docs/features/data/data-operations/#frozen-panes-and-zoom)
  - [Display views](https://www.sheetwrite.dev/docs/features/data/data-operations/#display-views)
- Data validation, protection and notes.
  - [Validation, protection and notes](https://www.sheetwrite.dev/docs/features/data/validation-protection-and-notes/)
- Right-to-left sheets.
  - [Right-to-left](https://www.sheetwrite.dev/docs/features/grid/options-and-presentation/#right-to-left-sheets)
- IME input, touch and screen readers.
  - [Inline editing](https://www.sheetwrite.dev/docs/features/grid/editing-and-clipboard/#inline-editing)
  - [Touch](https://www.sheetwrite.dev/docs/features/grid/touch/)
  - [Accessibility](https://www.sheetwrite.dev/docs/features/accessibility/)
- Light and dark themes, CSS tokens, and the stylesheet in a shadow root.
  - [Theme](https://www.sheetwrite.dev/docs/features/formatting/styles/#theme)
  - [Shadow DOM](https://www.sheetwrite.dev/docs/features/formatting/styles/#shadow-dom)

## 🚀 Quick start

With React (Vue and Svelte export the same `Sheetwrite` component):

```sh verify
npm install @sheetwrite/react
```

```tsx compile
import { Sheetwrite } from "@sheetwrite/react";
import "@sheetwrite/react/styles.css";

export const Prices = () => (
  <Sheetwrite
    columns={[{ key: "name", title: "Name" }, { key: "price", title: "Price", type: "currency" }]}
    defaultRows={[{ name: "Notebook", price: 12.5 }, { name: "Pen", price: 2.25 }]}
    height={400}
  />
);
```

With plain JavaScript:

```sh verify
npm install @sheetwrite/core
```

```ts compile
import { createGrid, initSheetwrite } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

await initSheetwrite();
createGrid(document.querySelector<HTMLElement>("#grid")!, {
  workbook: { activeSheet: "s", sheets: [{ id: "s", name: "Prices", rowCount: 2, columns: [
    { key: "name", header: "Name", width: 180, type: "text" },
    { key: "price", header: "Price", width: 100, type: "currency" },
  ] }] },
  data: { rowCount: 2, columns: { name: ["Notebook", "Pen"], price: [12.5, 2.25] } },
});
```

The grid fills its host, so give `#grid` a height. [Your first grid](https://www.sheetwrite.dev/docs/start/first-grid/)
goes on from here, and [Installation](https://www.sheetwrite.dev/docs/start/installation/) covers
bundlers, servers and loading the engine yourself.

## 📦 Packages

| Package | Version | What it's for |
|---|---|---|
| [`@sheetwrite/core`](https://www.npmjs.com/package/@sheetwrite/core) | [![core version on npm](https://img.shields.io/npm/v/@sheetwrite/core)](https://www.npmjs.com/package/@sheetwrite/core) | The grid, ribbon, store and formulas. Start here for plain JavaScript; every adapter installs it |
| [`@sheetwrite/react`](https://www.npmjs.com/package/@sheetwrite/react) | [![react version on npm](https://img.shields.io/npm/v/@sheetwrite/react)](https://www.npmjs.com/package/@sheetwrite/react) | React components, `Sheetwrite` and `SheetwriteGrid` |
| [`@sheetwrite/vue`](https://www.npmjs.com/package/@sheetwrite/vue) | [![vue version on npm](https://img.shields.io/npm/v/@sheetwrite/vue)](https://www.npmjs.com/package/@sheetwrite/vue) | Vue components, `Sheetwrite` and `SheetwriteGrid` |
| [`@sheetwrite/svelte`](https://www.npmjs.com/package/@sheetwrite/svelte) | [![svelte version on npm](https://img.shields.io/npm/v/@sheetwrite/svelte)](https://www.npmjs.com/package/@sheetwrite/svelte) | Svelte components, `Sheetwrite` and `SheetwriteGrid` |
| [`@sheetwrite/wasm`](https://www.npmjs.com/package/@sheetwrite/wasm) | [![wasm version on npm](https://img.shields.io/npm/v/@sheetwrite/wasm)](https://www.npmjs.com/package/@sheetwrite/wasm) | The Rust/WASM engine. Installs with the core; add it yourself to call the engine directly or pass its compiled modules |
| [`@sheetwrite/xlsx`](https://www.npmjs.com/package/@sheetwrite/xlsx) | [![xlsx version on npm](https://img.shields.io/npm/v/@sheetwrite/xlsx)](https://www.npmjs.com/package/@sheetwrite/xlsx) | Add it when users open or save Excel files. CSV and TSV need no add-on |
| [`@sheetwrite/charts`](https://www.npmjs.com/package/@sheetwrite/charts) | [![charts version on npm](https://img.shields.io/npm/v/@sheetwrite/charts)](https://www.npmjs.com/package/@sheetwrite/charts) | Add it when workbooks show charts |
| [`@sheetwrite/queries`](https://www.npmjs.com/package/@sheetwrite/queries) | [![queries version on npm](https://img.shields.io/npm/v/@sheetwrite/queries)](https://www.npmjs.com/package/@sheetwrite/queries) | Add it when workbooks refresh saved queries into tables |
| [`@sheetwrite/formula-assist`](https://www.npmjs.com/package/@sheetwrite/formula-assist) | [![formula-assist version on npm](https://img.shields.io/npm/v/@sheetwrite/formula-assist)](https://www.npmjs.com/package/@sheetwrite/formula-assist) | Add it for formula bar suggestions, learned from the workbook and accepted with Tab |

The add-ons are optional, and the core does not depend on them; each one's docs page shows how to
install it.

## How it compares

The [performance pages](https://www.sheetwrite.dev/docs/performance/) measure the grid, the data
engine, the formula engine, the XLSX codec, memory and download size, including scrolling and
editing against a widely used data grid. Each page gives its results first, then the method and
the command that repeats the run, and a run that did not finish shows as a failure, not as a time.
What Sheetwrite does not do as Excel does is listed in
[Compatibility limits](https://www.sheetwrite.dev/docs/reference/compatibility-limits/), and every
check behind the numbers above is in the
[compatibility results](https://www.sheetwrite.dev/docs/reference/compatibility-results/).

## 🤖 For AI agents

Point your agent at [`/llms.txt`](https://www.sheetwrite.dev/llms.txt): an index of the
documentation with the steps an agent should follow before it writes code.
[`/llms-full.txt`](https://www.sheetwrite.dev/llms-full.txt) holds every guide and every public
API declaration in one file, and each docs page has a Markdown copy at the same address ending in
`.md` (for example
[`/docs/start/installation.md`](https://www.sheetwrite.dev/docs/start/installation.md)), so an
agent can fetch one page's text without the HTML.

## Releases

The [release notes](https://www.sheetwrite.dev/docs/releases/) list each release's features,
measured performance and upgrade steps. Each package also has a `CHANGELOG.md`, linked from the
root [changelog](CHANGELOG.md).

## 🙌 Contributing

Contributions are always welcome: bug reports, docs fixes, Excel differences and features.
[CONTRIBUTING.md](CONTRIBUTING.md) has the setup and the checks to run, and everyone who takes
part agrees to the [Code of Conduct](.github/CODE_OF_CONDUCT.md). Report security vulnerabilities
privately, as [SECURITY.md](.github/SECURITY.md) describes.

## Support

Questions and bug reports go to the
[issue tracker](https://github.com/chh-ay/sheetwrite/issues/new/choose);
[SUPPORT.md](.github/SUPPORT.md) says which form fits.

## Licence

[MIT](LICENSE).

## Development

Contributor and CI tooling is pinned to Bun 1.5.0, Rust 1.100.1 with the
`wasm32-unknown-unknown` target, wasm-pack 0.15.1, and cargo-audit 0.23.0.
The Bun engine range in `package.json` describes supported consumers; the
`packageManager` field and `rust-toolchain.toml` define the exact contributor
toolchain. Node 26.15.1 is the CI and development runtime. Vercel hosts the tested
static docs output; it does not install the toolchain or run a build.

Bun 1.4.5 and Node 26.15.1 include the Brotli decoder fix for
[CVE-2026-111497](https://nodejs.org/en/blog/vulnerability/october-2026-security-releases),
and Node 26.15.1 fixes the `JSON.parse` flaw
[CVE-2026-143945](https://nodejs.org/en/blog/vulnerability/december-2026-json-parse-vulnerability).
Consumers need Node 26.15.1 or later, on the long-term support line: Node 24 lacks the `Uint8Array`
base64 and hex methods the packages call, and every earlier Node 26 has the `JSON.parse` flaw.
[Supported browsers](https://www.sheetwrite.dev/docs/start/installation/#supported-browsers)
lists every runtime.

```sh verify
rustup toolchain install
bun install --frozen-lockfile
bun run toolchain:install-wasm-pack
cargo install cargo-audit --version 0.23.0 --locked
```

The canonical clean-output proof builds in a temporary source export and never
deletes working-tree files:

```sh verify
bun run verify:clean-build
```

For the complete local CI graph, install the browsers once, then run the
non-browser graph and the browser tests. `browser:install` installs Chromium,
Firefox, and WebKit with their operating-system dependencies.

```sh verify
bun run browser:install
bun run verify:ci
bun run test:browser
```

Focused contributor commands remain available:

```sh verify
bun run build:packages
bun run typecheck
bun run lint
bun test
bun run build:examples
bun run verify:packed
bun run verify:bundlers
bun run size:report
```

`size:report` records package, bundle, stylesheet, and WASM sizes without enforcing a release ceiling.

Docs deployment uses the tested CI output. See [deployment setup](CONTRIBUTING.md#documentation-deployment)
for the required GitHub secrets and the production branch.
