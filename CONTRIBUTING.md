# Contributing

Contributions are always welcome, and thank you for considering one. A bug report with a small workbook that shows it, a fix to a confusing sentence in the docs, a formula that gives a different result from Excel's, or a whole feature: each one makes Sheetwrite better. If you are not sure where to start, open an issue and ask; a question is a contribution too.

Everyone who takes part agrees to the [Code of Conduct](.github/CODE_OF_CONDUCT.md). Report security vulnerabilities privately, as [SECURITY.md](.github/SECURITY.md) describes, never in a public issue.

[Architecture](docs/contributing/architecture.md) says what the engine, the store, the document controller and the grid each own, and how an edit and a frame travel through them.

[Design](docs/contributing/design.md) is the one design language for the grid UI and the website: spacing, structure, components and copy.

## Prerequisites

Use Bun 1.5.0, Rust 1.101.0 with `wasm32-unknown-unknown`, Node 26.15.1, and npm 12.2.3. Install the pinned Rust toolchain explicitly — rustup no longer auto-installs toolchain files for most commands — then install dependencies:

```sh
rustup toolchain install
bun install --frozen-lockfile
bun scripts/install-tools.ts wasm-pack
```

### Fast builds

Engine builds reuse `wasm-opt` output from earlier builds of the same engine on their own. Install [mbx](https://mr-boxington.jdx.dev/) too, so every checkout and worktree restores the Rust crates another one compiled and concurrent builds share one compiler budget: [Fast builds](docs/contributing/rust.md#fast-builds) has the setup for macOS and Linux.

## Development checks

Run the narrowest relevant test while editing, then run the full repository gate before submitting:

```sh
bun test path/to/focused.test.ts
NODE_ENV=development bun test packages/core/test
bun run verify:ci
```

Core unit tests also run with `NODE_ENV=development` in the existing Unit Tests CI job. Development-only checks must not change grid behavior. DOM probes that expect no diagnostics load the real styles; tests of warn-once checks use a fresh process so earlier widgets cannot consume their warnings.

Memory-release tests must separate engine ownership from the runtime. Native allocation counters measure the engine's thread, not concurrent test-runner allocations. JavaScript lifetime checks run in a fresh process and collect from a fresh timer callback. Where the retired object is something JIT-compiled code handles, such as engine memory, run that process with `BUN_JSC_useConcurrentJIT=0`: a compilation in flight keeps the values it profiled alive, and in the shared `bun test` process other suites keep starting them. Keep exact release assertions, and check a negative control with release disabled before changing the measurement or its deadline.

Browser changes also require `bun run test:browser`, against a docs build made with `bun run --filter @sheetwrite/docs build:test`: only that build has the `/test/` fixture pages the `@fixture` tests visit, and against a plain build a local run leaves those tests out and says so. Rust changes require `cargo test` from `crates/engine` and `bun run lint:rust`, which runs rustfmt, then Clippy on every crate for the native and WASM targets and fails when a lint count rises above `scripts/rust-lint-baseline.json`. A lower count only warns: pull requests leave the baseline alone and list the counts they lower in their description, and one pull request after each merge batch records them. Before you change Rust code, read [Rust code](docs/contributing/rust.md): the lint policy and the performance conventions every crate follows.

A change to the engine (the Rust source in `crates/engine`) or to its TypeScript callers must also pass two benchmark checks before it merges, not only at the release capture. For engine changes, run the paired formula gate against a checkout with a built base engine: `bun bench/src/formula-gate.ts --base <built-base-checkout>`, pinned to one idle core where the system allows it (for example `taskset -c <core>` on Linux). The gate loads only the engine packages from each checkout, so changes to TypeScript callers need the benchmark that covers their path. Use the quiet-machine release capture, `bun run src/formula-bench.ts` from `bench/`, only when updating release evidence. Run the engine memory probe described in [`bench/README.md`](bench/README.md#engine-memory-release-gate). Byte counters must not grow unless a reviewed `--accept-bytes` file names the exact candidate engine, row, maximum and measured reason (see [the formula gate](bench/README.md#formula-gate-for-changes-on-a-shared-machine)).

Every engine build, including CI's canonical artifacts, checks the optimized WASM function bodies in `scripts/wasm-factory.ts`. Each function must be at most **75,000 bytes**. This leaves 25,000 bytes below JavaScriptCore's **100,000-byte** `maximumOMGCandidateCost` ([WebKit source](https://github.com/WebKit/WebKit/blob/main/Source/JavaScriptCore/runtime/OptionsList.h)), above which its optimizing compiler does not compile a WASM function. The build prints the ten largest functions by name. Split large evaluator functions into `#[inline(never)]` `*_family` handlers; keep wasm-opt `--no-inline=*_family` before `-O3`, since LLVM's inline attribute does not control wasm-opt. Do not raise the budget to hide growth. Release builds retain names with `-g` only until this check; finalization removes the name section before packaging, so published WASM does not grow.

`verify:ci` is the broadest local pre-submit gate, though not a complete mirror of the pipeline — CI additionally runs the full browser matrix, coverage, and the production docs build. Matched timing comparisons run deliberately through the local protocol in `bench/README.md`, not as a required CI job. `verify:ci` prints `::workspace-node::<id>` before each step; `bun scripts/workspace-tooling.ts verify-ci --dry-run` lists every id with the exact command it runs, so you can re-run just the step that failed. [`scripts/README.md`](scripts/README.md) explains how the repository's scripts are organised and which handful you actually need.

Generated files are built, not committed, so pull requests that touch the same sources do not conflict over their output. `.gitignore` lists them. `bun run docs:generate` writes the API pages, the formula-function, Performance and generated reference pages, `docs/src/generated/*`, and `docs/public/llms*.txt`; the docs dev server, typecheck and site build run it first, after `bun run build`. The core build writes `packages/core/src/generated/function-metadata.ts` from the formula contract inventory. `bun run docs:check` renders the generated pages in memory and checks them with the authored pages, so a link to an API page or heading that no longer exists fails. The compatibility test set is generated in memory whenever it runs, from the formula contract inventory and the authored assertions in `scripts/conformance/formula-evidence.ts` (one line per default-engine function, in name order). Build output, benchmark evidence, and release artifacts remain uncommitted too.

The public API is reviewed in `scripts/public-api/<package>/<entry>.txt`, one file per entry point (`index.txt` for the root entry). Each export is one block: its kind and name, then its declaration with each member, array element and union arm on its own line, so pull requests that change different exports or different members do not conflict. `bun run api:check` fails on any added, removed or changed export until `bun run api:baseline` rewrites the files; review their diff with the change. Resolve a conflict in them like any text, or by running `bun run api:baseline` after a clean build: the check fails unless they match the built exports exactly.

A docs page says in its own head where it stands: `order` among the pages of its folder, `icon`, a shorter `menu` name if the title is long, and `section` if it belongs to another list. `bun run docs:generate` makes the sidebar, reading order, overview cards, and AI-readable text from that. Only a new top folder needs a line in `docs/src/lib/navigation.ts`. Formula-family reference pages and Performance pages are also generated; change their renderers in `scripts/formula-docs.ts` and `scripts/docs.ts`. When a page moves, add its old address and heading targets to `docs/src/lib/moved-pages.ts`. The deployment and local preview server keep old addresses working with permanent redirects.

After the initial 0.1.0 release, user-visible package changes require a Changeset created with `bunx changeset`. Private workspaces are excluded. `bun run changeset:ci` asks for one only when a pull request changes a published package's shipped files under `packages/<name>/`; a change to tests, test fixtures, benchmarks, scripts, docs or CI needs none, so don't add an empty changeset. All publishable packages are in one changeset `fixed` group, so every release moves them to the same version, because packages from different versions are not supported together (see the 0.5.4 release notes). A changeset for one package therefore publishes all packages again. Add a new publishable package to that group.

`@changesets/changelog-github` writes the CHANGELOG entries, so each entry links its pull request and author. Entries before 0.6.0 name only a commit. `.changeset/changelog.js` wraps it and writes a dependency update as one line with the new versions, because each change is already listed under the package it changed. `bun run changeset:version` reads this data from GitHub and needs `GITHUB_TOKEN`; the version workflow supplies it. Changesets never versions a private package, such as `@sheetwrite/bench`, so `bun run changeset:ci` rejects a changeset that names one.

Merged changesets update one version pull request. Merging it does not publish. After its version commit passes CI on `develop`, a maintainer starts the "Publish npm packages" workflow on `develop` (Actions tab, or `gh workflow run release.yml --ref develop`). Publication takes the newest successful `develop` push CI run of that commit, downloads and rehashes its canonical tarballs, skips versions already on npm, and publishes the rest in dependency order with provenance. Each package then gets a git tag `<package>@<version>`. The version gets one git tag `v<version>` and one GitHub Release, `Sheetwrite <version>`. The release is marked Latest only when no `v*` tag has a higher version. Its notes come from each package's CHANGELOG section for that version, in package order: core, wasm, formulas, xlsx, charts, react, vue, svelte, then new packages. Each changeset shows once: under "All packages" when every package in the release has it, or else under the first package that has it, with "Also in" and the other package names. Dependency-only entries and empty headings are left out. The notes end with links to the docs release post and to the changes since the previous version. A rerun updates the notes of the existing release. Releases from before 0.6.0 stay as one release for each package. To review the notes for a published version, run `bun scripts/release-notes-preview.ts <version> <output.md>`; the script does not change GitHub.

The release consumer fixtures (`test/consumer`, `test/release-locks/*` and the bundler fixtures) name each package as a tarball without a version, and CI installs that run's canonical tarballs into them. A release therefore changes no fixture: the version pull request needs no fixture commit.

If the GitHub release step fails after npm publication, re-run that failed "Publish npm packages" run. Do not start a new run from a later `develop` commit to repair it, because only packages published from the release commit go into the release. The rerun finds the versions on npm, creates the missing tags, and creates or updates `v<version>`.

The workflow cannot publish the first version of a new package. It publishes with npm trusted publishing, and npm accepts a trusted publisher only for a package that is already on npm. In the first release that includes a new package, a maintainer does these steps after the version commit passes CI on `develop`:

1. Find the newest successful CI run for the version commit: `gh run list --workflow ci.yml --branch develop --event push --status success --commit <sha>`.
2. Download its tarballs: `gh run download <run-id> --name canonical-release-artifacts --dir <directory>`.
3. Publish the new package from that directory, for example `npm publish <directory>/sheetwrite-<name>-<version>.tgz --access public --tag latest --provenance=false`. Use this tarball and no other one: the workflow compares the npm integrity with the canonical tarball and stops when they are different. Only this first version has no provenance.
4. On npmjs.com, add the trusted publisher to the new package: repository `chh-ay/sheetwrite`, workflow `release.yml`, environment `npm-release`.
5. Start the "Publish npm packages" workflow. It finds the new version on npm, checks its integrity and does not publish it again.

If the workflow starts before these steps, its first job stops before any package is published and names each package that is not on npm. Do steps 1 to 4, then start the workflow again.

Before a release, two local checks repeat the release path on your machine. `bun run release:verify` builds the canonical tarballs into `test-results/release-artifacts` (or, with `-- --artifacts <directory>`, verifies tarballs built before), and then runs the dependency audit, the packed and bundler consumers and the size report against them. `bun run release:audit` verifies the tarballs already in `test-results/release-artifacts`, runs only the dependency audit, and writes its evidence to `test-results/dependency-audit`.

Benchmark baselines and delivery-size budgets are reviewed evidence, not knobs for making a regression pass. Change a baseline only in a standalone, measured review that records the reason; never weaken correctness sentinels. The engine's delivery-size budgets in `scripts/size-budgets.json` are develop's CI-measured sizes plus a fixed 2,048-byte headroom that pull requests share: a pull request doesn't edit the file and states its Brotli change in its description, and after each merge batch that used headroom a separate pull request resets the budgets so the headroom comes back ([Performance conventions](docs/contributing/rust.md#performance-conventions)). Coverage is gated only by aggregate per-language floors in `scripts/coverage-thresholds.json`; every runtime source file is scored unless it has a documented exclusion there. The TypeScript line floor is 86%, down from 87% since the stable error message ids (#1572): each id and its text are written at the throw site, and the formatter wraps about 380 throws in error branches that no test reaches over several lines, so about 900 more lines count as uncovered without any existing code losing its tests.

The landing page's first-load size comes from the committed `scripts/size-report.json`. It is release evidence: the package size history pull request that publication opens refreshes it from the CI run of the published commit, so pull requests do not commit it.

Drawing code that most sheets never need stays out of the first load. Wrap it with `lazyPaintModule` from `packages/core/src/lazy-paint.ts` (a `LazyModule` of `lazy-module.ts` that also repaints), start `load()` as soon as a document holds something that needs it, and have painters read `loaded`, drawing without it until it arrives. Its arrival makes both renderers (the main thread and the render worker) read their windows again and repaint through one hook, `onPaintModuleLoaded`. Conditional formats' colour scales, data bars, icon sets and rule formulas load this way (`conditional-paint-loader.ts`); the validation of a document never does, so a document that validates is valid without them.

Behavior that only desktop Excel can confirm is listed in [Excel checks](docs/contributing/excel-checks/README.md), one file per check, with the input files, the steps and the expected results. A pull request that adds such a check adds a file there instead of claiming Excel verification.

## Code style

`bun fmt` (configured by `.oxfmtrc.json`) and rustfmt own formatting. Run
`bun run format` before you push; CI checks it with `bun run lint`.

A TypeScript source file under `packages/*/src` has at most 1,500 lines, as a
Rust one does. The files over it when the rule came in are listed under
`ceilings` in `scripts/ts-file-size-ceilings.json`, and the list never gains a
file (`bun scripts/check-ts-file-size.ts`, part of `bun run lint`). A listed
file may grow only with an entry under `raises`: the file, its new ceiling and
a one-line reason. The pull request states the raise and its reason, and the
lead approves it; a growth without one fails. Pull requests never edit
`ceilings`; one `bun scripts/check-ts-file-size.ts --update` after each merge
batch sets each ceiling to the file's size then and clears the raises.

Three rules the formatters cannot check, besides [Comments](#comments):

- **Separate the steps.** Put one blank line between the logical steps of a
  function (setup, the main work, the result), after a block that closes in the
  middle of a function, and between declarations and members. A function body
  that needs no blank line is usually short enough to read at a glance; one
  that needs many is usually several functions.
- **Ask for a cell's look.** What a cell shows is its own style over its
  column's. `cellLook` and `CellLooks` (`packages/core/src/cell-look.ts`) answer
  that, and `bun scripts/check-cell-look.ts` fails on code that reads a column's
  `cellStyle` or `numberFormat` itself.
- **Narrow, don't assert.** `noUncheckedIndexedAccess` makes every indexed read
  possibly `undefined`. A non-null assertion (`!`) is fine on a read whose index
  a loop bound or length check already proves in range. Anywhere else, narrow:
  return early, throw a `SheetwriteError` for a broken invariant, capture the
  narrowed value in a `const`, or have the helper return it. Never cast with
  `as` to hide a missing check.
- **Keep TypeScript in step with the engine.** When you add or change a
  Rust/WASM export, update its TypeScript callers in the same change. Check
  every call site of the capability, not only the one you were working on;
  core reads the engine's generated declarations. Where a bulk or packed
  export exists, use it instead of calling a per-cell or per-row export in a
  loop, and move callers of a superseded export to its replacement. Keep a
  scalar loop only where the bulk call would change behaviour (validation,
  ordering, partial failure) or measures slower, and say why in a comment.
  A faster engine path that TypeScript does not call does not make the
  product faster.

## Comments

This rule covers every language in the repo. A comment says what the code
can't:

- the reason for the approach, and the alternative it rejected;
- its payoff and its tradeoff;
- the invariant it relies on, or the Excel or file-format rule it follows;
- the measurement behind a choice.

Leave out everything else:

- **Narration.** What the next lines do, what the name already says, or what
  an assertion checks.
- **History.** "As before", "now", "no longer", "used to", the story of a bug
  and how it was found. These belong in the commit message. An issue number
  that holds a design decision may be cited; one that tells a bug's story may
  not.
- **Pull request and issue narratives.** What a change did, which review asked
  for it, what is planned next.
- **Justification of something else.** A comment explains the code it sits on,
  not a neighbouring choice or another module.

A comment is one to three lines; a module's design note may be longer. A doc
comment on a shared item says what the item is for and what it expects, and is
left out when the name already says both. When code changes, its comments
change in the same commit: a comment that no longer matches the code is worse
than none. Doc comments (`/** */`, `///`, `//!`) stay doc comments, and
commented-out code is deleted.

Tests follow the same rule. A test's name says what it checks, so no comment
restates it. A comment in a test says what the name can't, such as where the
expected values come from (an Excel recording, a published table) or why the
test is built the way it is.

[Rust code](docs/contributing/rust.md#comments) shows the rule on examples from
the crates.

## Building UI

Core's chrome builds its DOM with two helpers from `packages/core/src/dom.ts`:
`h` for HTML and `s` for SVG. They create real nodes directly, with no virtual
DOM. `bun run lint` fails on `document.createElement` or `createElementNS`
anywhere else in `packages/core/src`. The exceptions are the paint modules the
render worker shares (`canvas-paint.ts`, `cell-fill-paint.ts`), listed with
their reason in `oxlint.config.ts`. The framework packages keep their framework's
rendering.

```ts
const remove = h(
  "button",
  {
    type: "button",
    class: ["sheetwrite-button", is_danger && "sheetwrite-danger"],
    "aria-label": "Delete rule",
    on: { click: (event) => delete_rule(event.shiftKey) },
  },
  h("span", { class: "sheetwrite-icon-slot", "aria-hidden": "true" }),
  label,
);
const glyph = s("svg", { viewBox: "0 0 20 20", "aria-hidden": "true" }, s("path", { d: PATH }));
```

- **Props** are the element's own writable properties (`type`, `hidden`,
  `tabIndex`, `htmlFor`…), plus `role`, `aria-*` and `data-*` attributes. A
  readonly property, a method or an unknown key does not compile. A null or
  undefined value is skipped. A string in place of the props is the class.
- **`class`** is a string or a list; false, null and undefined entries are
  skipped.
- **`on`** attaches listeners by event type, each typed by its event
  (`click` gets a `MouseEvent`). `onclick` and the other handler properties
  are not props.
- **`style`** is an object of camelCase CSS properties and `"--name"` custom
  properties, never a string.
- **Children** are nodes, strings and numbers; false, null and undefined are
  skipped, so a conditional child needs no empty string.
- **`s`** sets every key but `class`, `style` and `on` as an attribute, from
  the attributes the chrome draws with. Add a name to `SvgAttribute` in
  `dom.ts` when a drawing needs one.

Set up a new element through its props instead of `setAttribute` or
`className` calls after `h`. Calls that change a live element's state stay as
they are. `bun run src/dom-bench.ts` in `bench/` compares `h` with the same
element built by hand; `h` stays within 5 % of it.

## Naming

A camelCase name marks the public API. Everything internal is snake_case, so
you can tell from a name alone whether it is public.

- **Public API: camelCase or PascalCase.** Exported functions and variables,
  the public methods and properties of exported classes, option keys, events
  and payload fields are camelCase. Types, interfaces and classes are
  PascalCase. Parameters of exported functions and public methods appear in
  the declaration files, so they are camelCase too.
- **Internal TypeScript: snake_case.** Non-exported functions, local variables,
  other parameters, private class members (`private` and `#name`), internal
  members and module-private helpers.
- **Constants: UPPER_SNAKE_CASE**, exported or not.
- **Names that stay as they are.** Persisted snapshot, operation and sync keys,
  wire and DOM names, and names a framework requires (React props, DOM event
  handlers, Vue and Svelte conventions) keep their spelling. Object and
  interface keys belong to a data shape, so they keep theirs too.
- **Destructured keys** keep their key and get a snake_case alias:
  `const { rowIndex: row_index } = cell`.

`bun run naming:check` enforces this, and CI runs it. It lists every
non-exported function, local variable, parameter and private member whose name
is not snake_case, and fails when there is one.
`bun scripts/snake-case-internals.ts apply` renames them with the TypeScript
checker. When a new name would clash with one already in scope, pick a name in
`scripts/snake-case-internals.names.json`. Generated `*.gen.ts` files are
skipped.

## Adding a glyph

Every command the toolbar, the ribbon, the context menu or the sheet tab menu
shows gets its own glyph on the command icon sheet. Reuse a glyph only for the
same action, such as Sort View A to Z and Z to A. Two different commands next
to each other must not look the same.

1. Draw it in `scripts/icon-glyphs.ts`. Each row of `ICON_ROWS` is one command
   family. Add the glyph in a free cell of its family's row, or start a new row
   at the end. The layout is public, so a published glyph never moves or
   disappears; the generator fails if one does.
2. Run `bun run icons:generate` (`bun scripts/icon-sheet.ts`). It writes
   `icons.svg`, `icons.css`, `icons.json` and `icon-names.ts`; never edit
   those by hand. `bun run lint` fails while they are stale.
3. Show it with `icon: "<name>"` on the command (`ribbon-model.ts`,
   `context-menu.ts`) or with `iconNode(name, overrides)`, so a host's
   `config.icons` override applies. Then run `bun run api:baseline`, because
   `ICON_NAMES` is public API: it lists the new name in
   `scripts/public-api/core/index.txt`.

Draw in the sheet's style, so the set reads as one family:

- **Grid.** A 24-unit cell, drawn for 16 and 20 px. Keep the drawing between
  about 2.5 and 21.5 units, centred, and leave the cell's edge empty.
- **Stroke.** Plain path strings use the 1.6 stroke with round caps and joins.
  Never fill a shape solid. The tones are `tint(d)` (a 24 % fill that marks
  the cells or thing the command affects), `guide(d)` (dotted context, such as
  neighbouring rows or an empty place) and `bold(d)` (2.6, only where weight
  is the meaning; a zero-length bold stroke such as `M6 13h.01` draws a dot).
- **Corners.** Frames use the 1.5-unit radius: use `frame(x, y, w, h)`, or
  `tab()` for sheet tabs.
- **Grammar.** Reuse the family's parts instead of inventing new ones. Rows are
  horizontal lines and columns vertical lines with no outer frame. Insert adds
  `M19 9.5v5M16.5 12h5` (a plus), and Delete adds `m16.5 9.5 5 5m0-5-5 5`
  (a cross). Arrow heads are 2 to 3 units. Funnels, documents, the lens and the
  chart axes are constants at the top of the file.
- **Size.** `icons.svg` loads with the first icon, so keep each path tight:
  the shorter of absolute and relative commands, at most two decimals, and implicit line-tos.

Check the result at real size before you open the pull request. Render every
glyph at 16 and 20 px in light and dark through `icons.css`, the way the UI
draws it, and compare the new glyph with its row neighbours. Put that contact
sheet, before and after, in the pull request body. A glyph that looks right at
3× can still blur or crowd at 16 px.

## Documentation deployment

CI builds the docs with the package outputs from the same run. It packages
`docs/dist/client` as `.vercel/output`, then runs browser tests against
`.vercel/output/static`. CI does not deploy: the live site describes the
published packages, and `develop` holds changes that are not released yet.

`.github/workflows/docs-deploy.yml` builds the packages and the docs from one
commit on `develop` and deploys them to Vercel. It runs in two ways:

- `release.yml` calls it with the release commit, after npm publication and the
  GitHub release.
- A maintainer starts **Deploy Production Docs** by hand with a release tag
  (for example `@sheetwrite/core@0.6.1`) or a later `develop` commit. Use it
  after the release size-history pull request merges, or for a docs-only fix.
  The run fails for a commit that is not on `develop`, whose
  `@sheetwrite/core` version has no release tag yet (the version pull request
  merged but npm has not published it), or that has a pending changeset that
  releases a package. In each case the docs would describe changes npm does
  not have yet. An empty changeset releases nothing, so it does not block.

Add these secrets to the GitHub `Production` environment or the repository:

| Secret | Value |
|---|---|
| `VERCEL_TOKEN` | A Vercel token with access to the existing Sheetwrite project |
| `VERCEL_ORG_ID` | The `orgId` from the existing project's `.vercel/project.json` |
| `VERCEL_PROJECT_ID` | The `projectId` from that same file |

Keep the existing Vercel project and domain. These IDs let the CLI select it on
a fresh runner without a local project link. Do not commit tokens or env files.
Missing secrets fail the deployment job before the Vercel CLI runs.

`vercel.json` disables automatic Git deployments. Source deployments fail with
a prebuilt-only message, so Vercel cannot install tools or rebuild the library.

To package an existing local docs build without rebuilding it:

```sh
bun run docs:prepare-deployment
DOCS_OUTPUT_DIR=.vercel/output/static bun run test:browser
```

The package step replaces only `.vercel/output`. It preserves the project link
and other `.vercel` files. IndexNow runs only after a successful production
deployment and reads the deployed sitemap; local builds and PR checks do not
send a notification. The IndexNow key file at the site root
(`docs/public/<key>.txt`) is public by design, not a secret.

See [SUPPORT.md](.github/SUPPORT.md) for issue routing and [SECURITY.md](.github/SECURITY.md) for private vulnerability reports.
