# Repository scripts

`package.json` has ~55 root scripts. **You need four.** Everything else belongs to
CI or the release process. This file is a guide, not an inventory — for the full
list, read `package.json`.

## Contributing a change

```sh
bun install --frozen-lockfile     # once
bun scripts/install-tools.ts wasm-pack  # once — pinned, checksum-verified wasm-pack

bun test path/to/focused.test.ts  # while editing
bun run verify:ci                 # before you push
```

That is the whole path. `verify:ci` is the broadest gate you can run locally, and
passing it means a pull request will usually be green.

Two kinds of change need one more command:

| If you changed | Also run |
|---|---|
| Anything rendered in a browser | `bun run test:browser` (first time: `bun run browser:install`) |
| Rust under `crates/engine` | `cargo test`, from `crates/engine` |

## What `verify:ci` covers, and what it does not

It is composed as `VERIFY_CI_NODES` in `scripts/workspace-tooling.ts` and runs, in
order:

1. Tooling contract tests, JavaScript dependency audit, `cargo test`, `cargo audit`
2. Package builds. The four release cargo builds (`build:rust`) run at once first, so their
   single-threaded link-time optimization overlaps; each package build then reuses its output
3. Clean-export check, typechecks, lint, unit tests, example builds, Node ESM resolution
4. Packed-consumer and bundler-consumer installs
5. Public API check and benchmark smoke
6. Delivery-size report

**It is not a complete mirror of CI.** The pipeline additionally runs the full
browser matrix, coverage thresholds, and the production docs build. Matched
timing comparisons run deliberately through the local protocol in
`bench/README.md`, not as a required CI job. A green `verify:ci` is strong
evidence, not a guarantee.

CI starts preflight, the canonical artifact build and the Rust tests
independently. The Rust job runs the engine, history and queries tests once,
under coverage. After the artifact build, separate jobs run the package suites under coverage
(`test:coverage:ts`), the other unit suites (`test:unit:uncovered`), the type,
public API and generated-docs checks, and the benchmark smoke, so each unit
suite runs once. Package consumers still verify the same canonical tarballs. Rust build caches are
separate for release and coverage profiles; tool versions and build inputs
identify their keys. Bun caches contain downloads, not `node_modules`, and
every job still installs with the frozen lockfile. Browser caches contain
engines, not system libraries. Jobs outside the Playwright image install
Chromium without apt and start it once; only if it cannot start do they
install its system packages.
The production browser suite runs in three shards with two workers each.
Required CI waits for every shard. The production docs job also checks that
the examples load the XLSX backend only through lazy imports
(`verify-example-xlsx-isolation.ts`). Pull requests do not deploy docs.

When it fails, it prints `::workspace-node::<id>` before each step. Node ids are
not always script names — `audit:javascript` is `bun scripts/dependency-audit.ts`,
`test:rust` is `cargo test` in `crates/engine`. To map an id to the exact command:

```sh
bun scripts/workspace-tooling.ts verify-ci --dry-run
```

That lists every node with its command, so you can re-run only the step that
failed instead of the whole gate.

## Naming, so you can find things

Scripts are grouped by prefix. Knowing the prefix is usually enough to find what
you want without reading all of them:

| Prefix | What lives there |
|---|---|
| `build:` | Compiling packages, examples, the WASM engine, the docs site |
| `test:` | Test suites — unit, browser, coverage, tooling contracts |
| `typecheck:` | TypeScript, whole workspace or narrowed to one part |
| `verify:` | Composite gates that prove a real consumer scenario works |
| `api:` | Public API surface: report it, gate it, re-baseline it |
| `size:` | Delivery-size measurement and history |
| `docs:` | Generating, checking, and packaging the documentation site |
| `compatibility:` | The Excel/Sheets conformance lab |
| `release:`, `changeset:` | Release machinery — maintainers only |

Add a new script under the prefix that owns it. A script nobody can categorise is
a script nobody will run.

## Things worth knowing before you touch them

- **The release's visual sweep is `test:ui-sweep`.** It captures every built
  page and the spreadsheet's interactive states at phone, tablet and desktop
  widths, in both themes, in Chromium and WebKit, and checks each capture in
  the page. It needs the packages and the docs built and takes about half an
  hour; [`ui-sweep/README.md`](ui-sweep/README.md) has the phases and checks.
- **Published JavaScript is not minified.** Consumers' bundlers minify their
  own builds; readable package files keep stack traces and debugging in
  `node_modules` useful. The size report measures the packed files;
  `size-history.json` records published releases, not unreleased measurements.
- **Package assembly has one owner: `release-artifacts.ts`.** Packed-consumer
  verification, delivery-size measurement, and bundler fixtures use its release
  file selection and manifest policy, even without `--artifacts`. To pack
  already-built workspace outputs without rebuilding or checking release tools
  and git cleanliness, run
  `bun scripts/release-artifacts.ts pack --output <empty-directory>`.
  This writes tarballs only; release preparation additionally builds, checks the
  toolchain/tree, and writes the canonical manifest. Existing `--artifacts`
  inputs continue to consume and verify those canonical tarballs.
- **Release consumer fixtures have no versions.** `test/consumer`,
  `test/release-locks/*` and the next, vite and webpack bundler fixtures name
  each Sheetwrite package as a version-free tarball, such as
  `file:artifacts/sheetwrite-core.tgz`. Their locks pin only third-party
  packages; a Sheetwrite entry holds only that `resolved` path.
  `installCanonicalTarballs` in `release-lock-integrity.mjs` copies the
  canonical tarballs there and fills the entries, so a release changes no fixture.

- **`docs:generate` owns `docs/src/generated/*`, the API, formula-function,
  Performance and generated reference pages, `docs/public/llms*.txt` and the
  changelog feed (`docs/public/changelog/rss.xml`)**.
  None of it is committed: `.gitignore` lists it, and the docs dev server,
  typecheck and site build generate it first, after the packages are built.
  `GENERATED_CONTENT_DIRECTORIES` and `GENERATED_CONTENT_PAGES` in
  `docs/src/lib/generated-content.ts` name the owned pages. `docs:check`
  renders them in memory and checks them with the authored pages, so a
  hand-written link to a page or heading that no longer exists fails without a
  generated copy on disk. The agent-readable files contain authored guides and
  API declarations from the same inputs as the site. `docs-feed.ts` writes the
  feed from the release registry in `docs/src/lib/releases.ts`.
- **`function-metadata.ts` writes the core function table**
  (`packages/core/src/generated/function-metadata.ts`, not committed). The
  core build and typecheck run it first; `test:unit` runs it and
  `docs:generate` before the unit suites.
  Source TSDoc `@example` blocks use `ts` or `tsx` fences. The generator marks
  them for type checking, including examples in member rows. Use `@see Symbol`,
  `@see {@link Symbol | Label}`, or a guide URL for related links.
  `docs:check` requires examples for the starter entry points in
  `REQUIRED_API_EXAMPLES` in `docs.ts`. Add to this list when the starter
  surface grows.
- **`docs:prepare-deployment` packages an existing docs build** as
  `.vercel/output`. It does not build packages or install tools. CI tests and
  deploys this output; Vercel does not rebuild it. See
  [deployment setup](../CONTRIBUTING.md#documentation-deployment) before enabling
  production deployment.
- **Benchmarks live in the `bench` workspace**, not here:
  `bun run --filter '@sheetwrite/bench' bench:verify`. Baselines under
  `bench/results/` and the delivery-size budgets are reviewed evidence — changing
  one to make a regression pass defeats the gate's only purpose.
  On failure, the verifier prints the failing family and its measured artifact
  to stderr. The structured error and raw evidence remain in
  `test-results/performance-gates/`.
- **`compatibility:capture:*`, `compatibility:excel:*` and `compatibility:roundtrip:libreoffice`** need
  external applications or credentials. They are run deliberately, when refreshing
  the oracle corpus, not as part of a normal change. `compatibility:excel:workbook`
  writes the workbook a maintainer calculates in desktop Excel, and
  `compatibility:excel:read` records the results Excel saved; see
  [the compatibility formulas check](../docs/contributing/excel-checks/compatibility-formulas.md).
- **`engine-compare.ts` shows what a change does to results.** It runs two built
  `packages/wasm` folders, such as a release and a branch, on the same recorded
  and generated workbooks, formulas and edits, and compares everything the
  engine shows after each step. A difference comes with the smallest workbook
  that still shows it. A change that is meant to give other results adds each
  one to `engine-compare/approved/`, one JSON file with the reason and Excel's
  result. A change to the engine's exports updates `engine-compare/driver.ts`
  with it: a build inside a checkout is driven by that checkout's own driver.
- **`core-edits.ts` checks core's own undo, redo and reload** on the same
  generated edits, through the real document of a built `@sheetwrite/core`, and
  with `--peer` while another person edits. `export-calls.ts` calls every export
  of a built engine with generated arguments. Each writes one line per case or
  call, so two builds are compared by their files.
- **`excel-score.ts` counts how often a build agrees with recorded Excel
  results**, function by function. With two builds it lists the rows that got
  better and worse. The recordings aren't in the repository. Each JSON file has
  `groups`; a group has an `id`, the cells it starts from (`cells`, or a `grid`
  from A1), the cell `at` which formulas are entered, and `results`: each with a
  `formula`, Excel's `value` (`{ n, bits }`, `{ t }`, `{ b }`, `{ e }` or null)
  and, for a spill, its `spill` range and `values`. A group of edits has `steps`
  and the ranges read `after` them. `engine-compare/recordings.ts` has the types.
- **`release:*` assumes a clean tree and specific artifact layouts.** Running it
  casually produces confusing local state. Contributors only ever need
  `bunx changeset` to add a changelog entry.
