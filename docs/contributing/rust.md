# Rust code

These rules cover the Rust crates: what they all share (`crates/base`), what a
workbook contains (`crates/document`), the CSV and TSV reader and writer
(`crates/delimited`), the engine (`crates/engine`), comparing two versions
(`crates/history`), the query steps (`crates/queries`), Excel files
(`crates/xlsx`) and the `sheetwrite` program (`crates/command-line`). Three more
crates make the WebAssembly modules that a page or a Node process loads, one
each for the engine, the comparison and the queries: `crates/wasm`,
`crates/wasm-history` and `crates/wasm-queries`. Only these three know
JavaScript; all others build and test as plain Rust libraries. The modules run
on one thread. The engine is the reason people pick
Sheetwrite, so speed, code size and predictable failure come before
convenience. The decision behind them is on #325.

## Checks

```bash
bun run lint:rust                    # rustfmt, crate and module dependencies, then Clippy against the baseline
bun scripts/rust-lint.ts --report    # warning counts per lint and crate, as a table
bun scripts/rust-lint.ts --update    # record lower counts and shape ceilings after a fix
bun scripts/check-engine-exports.ts  # after build:packages: callers of generated bindings
```

- **One lint set.** The root `Cargo.toml` holds the workspace's lint tables,
  and each crate takes them with `[lints]` and `workspace = true`;
  `bun scripts/rust-lint.ts` fails when a crate sets lints of its own. The repo
  root also holds the one `.clippy.toml` and `.rustfmt.toml` that all crates
  use.
- **Every build is linted.** Clippy runs on the native build with tests and
  on the shipped WASM library.
- **Counts can only go down.** Lints that still have violations are set to
  `warn` while they are fixed. `scripts/rust-lint-baseline.json` holds their
  count per crate. The check fails when a count rises above it, so a new
  warning fails CI like an error. A pull request never raises a count: a
  change that adds a warning fixes it, or carries an item-level `expect` with
  a measured reason. A count below the baseline only warns. Pull requests
  don't edit the baseline, so two of them never conflict in it. Each one lists
  the counts it lowers, before and after, in its description. Right after each
  batch of merges, one pull request runs `bun scripts/rust-lint.ts --update`
  to record the lower counts, so slack from fixed warnings never outlives one
  batch. The shape ceilings in `scripts/rust-shape-exceptions.json` work the
  same way: they only go down, and the same batch update lowers them.
- **Deny once clean.** When a lint reaches zero in all crates, set it to
  `deny` in the workspace table. The lint groups and every lint without warnings
  are denied already.
- **Builds have no warnings.** CI builds the packages and runs the Rust tests
  with `RUSTFLAGS="-D warnings"`, so any compiler warning fails the pull
  request. A rustc lint that still has violations is therefore "allow" in the
  `[lints]` tables, and `scripts/rust-lint.ts` turns it back into a warning
  for its Clippy runs (`COUNTED_RUSTC_LINTS`), so the baseline counts it like
  a Clippy lint until it reaches zero and is denied.
- **Crates and modules keep their layers.** `scripts/check-crate-dependencies.ts`
  lists the crates each crate may depend on, and which crates may use a
  JavaScript binding such as `wasm-bindgen`. A new crate adds its row. Inside a
  crate, modules that depend on each other in a circle can't be read, tested or
  replaced alone, so a cycle may only shrink. `scripts/rust-module-cycles.json`
  lists today's cycles and who uses whom in them. The check names the lines
  that pull another module in, or that add a use between two modules already
  there. Pass what a lower module needs into it instead of naming the higher one.
  After a batch of merges, `--update` records the cycles that became smaller.
- **Spelling and dependencies.** The same check runs `typos` over the crate
  sources (`.typos.toml` lists the Excel function names it would flag) and
  `cargo deny` for the licenses, bans and sources of every dependency
  (`deny.toml`).
- **No unused or brand-new dependencies.** The `[workspace.lints.cargo]` table denies
  `unused_dependencies`. `.cargo/config.toml` sets a minimum publish age of
  seven days, so `cargo update` resolves only to releases that old; versions
  already in a `Cargo.lock` stay. To take a newer release on purpose, such as
  a fix for a yanked series, run
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update -p <crate> --precise <version>`
  and say why in the pull request.
- **File and module shape.** The same check reads every `.rs` file in the
  three crates. A source file aims for 800 lines without its `#[cfg(test)]`
  code (the check lists the files over it) and may not pass 1,500. Tests live
  in a sibling `tests.rs` or `<module>_tests.rs`, and a test file may not pass
  1,000 lines. A module with two or more `x_*.rs` parts beside `x.rs` moves
  into an `x/` folder, and each `pub use` re-exports one item, so `mod` and
  `pub use` lists read one sorted item per line. A function of 25 or more lines
  has a blank line between its steps, unless its body is a single expression.
  The files that broke these
  rules when they were adopted are listed in
  `scripts/rust-shape-exceptions.json`. Its entries only shrink: `--update`
  lowers a ceiling or drops an entry, never adds or raises one, and a pull
  request never raises one by hand. A file may sit below its ceiling for a
  while, so that a move made ahead of an open change leaves room for it; the
  check lists such entries, and `--update` lowers them. Before adding code to
  a file over its cap, move an area out of it into its own module, in its own
  pull request.

The engine's exports are in `crates/wasm`, one file per topic. An export has a
JavaScript name, its docs and the conversions, and calls `sheetwrite_engine`
in one line; what it does is decided there. An export that can fail returns
`Result<_, JsError>`, and wasm-bindgen throws the error once the store is free
again. Never throw from inside Rust (`throw_str`, `unwrap_throw`): that leaves
the store borrowed, and every later call on it fails. `bun run lint:rust`
refuses it.

The existing Type Checks & Generated Docs job checks these exports. Every
exported Rust function and method names its JavaScript binding with an
explicit camelCase `js_name`; constructors are the exception. The check also
resolves the built default, full, history and query declarations against
executable sources in `packages`, `test` and `bench`; generated output and type-only
declarations do not count. Remove an uncalled export unless it is public API
on purpose. In that case, add `/// @enginePublic <reason>` to its Rust docs,
so the generated declaration carries the reason. A bare marker does not pass.
Run with `--report` to list the callers and public reasons.

Result buffers cross the boundary once. Expose a buffer through a `take*`
method that moves it out (`std::mem::take`), not through a getter that clones
it on every read. Review enforces this rule; a cloning getter is not reliably
distinguishable from a small fixed result in a source check.

## Fast builds

An engine build spends its time in two places: compiling the crates
(into the workspace's one `target/`) and running `wasm-opt` inside `wasm-pack`. Two
caches cover them. Neither changes what the build writes: the packaged `.wasm`
files are byte-identical with and without them.

**Compiler outputs: mbx.** [mbx](https://mr-boxington.jdx.dev/) wraps rustc
and keeps one store of compiled crates per machine, keyed by their inputs with
checkout paths replaced by placeholders, so a second checkout or worktree
restores the dependencies a first one compiled. It also shares one pool of
compiler permits between concurrent builds and keeps its store within a disk
budget. Leave `share_workspace_root` at its default, `false`: turning it on
rewrites the source paths in the engine's panic locations. CI uses it through
its GitHub Action. To set it up on a Mac or Linux machine:

```sh
mbx setup                      # installs the Cargo shim; prints the directory to put first on PATH
mbx settings set gc.max_total_size 30GiB   # one disk budget for everything mbx keeps
mbx settings set scheduler.reserve_cpus 2  # keep cores free for the editor and browser
mbx settings set learned_incremental false # never compile the engine incrementally (below)
mbx doctor
```

Put the shim directory that `mbx setup` prints first on `PATH` for every
shell, including non-interactive ones (`.zshenv` for zsh; on macOS it is
`mbx/bin` under Application Support, on Linux under the XDG data directory).
`wasm-pack` runs `cargo` from `PATH`, so package builds then go through mbx
too. `command -v cargo` shows which one runs; `MBX_DISABLE=1` turns mbx off for
one command. Check reuse by building the engine in a second checkout: the
build summary (`mbx[cache]: N hits, …`) should report hits for every
dependency.

**Never build the engine incrementally.** Outside CI, mbx by default compiles
a workspace crate it has seen change with its own incremental state, and it
does that for the engine. An incremental release build of the engine is a
different program from the one CI publishes: on the same source it had
17 more functions and ran lookups and iterative finance up to 2.5 times
slower, so benchmark results from it are wrong. `learned_incremental = false`
turns that off for every build. The engine builds (`build-rust` in
`scripts/workspace-tooling.ts` and the package builds through
`scripts/wasm-pack.ts`) also turn incremental compilation off in Cargo and in
mbx for themselves, and fail when mbx reports an incremental compilation
anyway (`scripts/engine-release-build.ts`). A plain `cargo build --release` in
`crates/wasm` has no such guard, so keep the setting off.

mbx moves each checkout's `target/` into its cache directory and leaves a
`target` link behind, which it prunes within the budget. Checkout tools that
copy ignored build directories into each new copy would copy that link too,
pointing every copy at one target directory; with such a tool, keep `target/`
in place with `mbx settings set target.views false`. Ordinary git worktrees
need nothing.

**Line numbers in backtraces.** Test builds hold no debug information. A failed
assertion still names its file and line, but a backtrace shows only function
names. To see the lines, too, set it for one command:

```sh
RUST_BACKTRACE=1 CARGO_PROFILE_DEV_DEBUG=line-tables-only cargo test -p sheetwrite-engine NAME
```

Cargo keeps both builds, so going back compiles nothing again. A debugger needs
`CARGO_PROFILE_DEV_DEBUG=full`.

**`wasm-opt` outputs.** The package builds run `wasm-pack` through
`scripts/wasm-pack.ts`, which puts `scripts/bin` first on `PATH`; `wasm-pack`
runs the first `wasm-opt` it finds, so `wasm-opt` goes through
`scripts/wasm-opt-cache.ts`. That keeps each optimized output under the
SHA-256 of the input `.wasm`, the `wasm-opt --version` of the binary that
would run and its flags from `Cargo.toml`; an engine whose code did not change
skips `wasm-opt` entirely, and the restored file is the one the same command
wrote. A miss runs the first other `wasm-opt` on `PATH`, which `mise.toml`
pins. With
`mbx` on `PATH`, the miss runs under `mbx reserve` on one core of the same
pool as the compilers, with one `wasm-opt` thread (`BINARYEN_CORES=1`):
`wasm-opt` gains little from threads, and a build no longer starts one thread
per core alongside every other build. The output is the same with any thread
count.

| Variable | Default | Meaning |
| --- | --- | --- |
| `SHEETWRITE_WASM_OPT_CACHE` | `sheetwrite/wasm-opt` in the user cache directory (`XDG_CACHE_HOME` or the `.cache` home directory on Linux, `Library/Caches` on macOS) | Store directory; `off` runs `wasm-opt` every time |
| `SHEETWRITE_WASM_OPT_CACHE_MAX_MIB` | `2048` | Store budget; the least recently used outputs go first |

Windows builds keep `wasm-pack`'s own `wasm-opt`: the shim is a POSIX shell
script.

**In CI.** Each job that runs Cargo runs the GitHub Action of mbx, which restores
that job's compiled crates from the GitHub Actions cache. The Canonical
Artifacts job also restores the `wasm-opt` store. Pushes to `develop`, and the
docs build of a release, save new entries; pull requests only restore them.

## Lint policy

What the lint set asks for, and how to satisfy it here.

- **Never write code only to please a lint.** Write what you would write without
  it. If a lint then complains, either the code is wrong or the lint is; change
  the one that is wrong.
- **What can go wrong is handled; what can't says why.** Whatever depends on a
  file, on typed text, on a formula's arguments, on a size that a user can
  choose or on the app's data returns a `Result`, a `FormulaError` or an
  `Option`. A panic there would stop the whole engine. What only our own code
  decides is a plain index, or `expect` with the reason: "the header row was
  read above", not "header missing". Never turn it into a quiet
  `unwrap_or_default()`: that hides our mistake behind a wrong result. `unwrap`
  and `panic!` are for tests.
- **An edit says our own mistake as `ChangeRefusal::Fault`** where the function returns
  a `Result` anyway and the edit is taken back. Never return one after the first write
  of a step; use `expect` there.
- **An error whose cause says nothing is `map_err(|_| OurError)`.** Where one of
  our errors always comes from the same foreign one, write `From` and use `?`. A
  result that nobody needs is `_ = call();`. To release a variable early, write
  `drop(value)`: `_ = value` keeps it until the end of the block.
- **`unsafe` is denied.** A site that stays needs a measured reason: the safe
  version was slower on the formula gate or in instruction counts, on Linux
  and on the Mac. It carries a narrow `#[expect(unsafe_code, reason = "...")]`
  on the smallest item possible and a `// SAFETY:` comment that proves the
  invariant, like `zeroed_vec` in `transfer.rs`. Whoever changes `unsafe` code
  runs the tests that reach it under Miri once, by hand:
  `cargo +nightly miri test -p sheetwrite-engine --lib <test>`. Where a small
  bound covers the code, a Kani proof (`cargo kani -p sheetwrite-engine`) does
  more; it isn't committed, and the pull request says what it covered.
- **Exceptions are `expect`, with a reason.** `#[expect(lint, reason =
  "...")]`, on the item, never on a whole module. An `expect` fails the build
  once its lint stops firing, so an exception goes away with its cause;
  `allow` attributes are denied. When the reason is speed or code size, say
  what was measured.
- **Numbers convert through `number_conversion`.** An `as` cast can truncate, wrap,
  drop a sign or round, and says none of it. New code converts through
  `crates/base/src/number_conversion.rs`, the one home of `as`. The engine still has
  older casts, so `as` and the lossy cast lints are `warn` and the baseline
  holds their count, which only goes down. Its functions name
  their rule: `usize_from_u32` widens losslessly (a compile-time assertion
  proves `usize` holds every `u32`), `u32_from_usize` narrows a length or index
  of our own and stops when it doesn't fit, `f64_from_usize` widens a
  count, and `excel_integer` applies Excel's rule for whole-number arguments:
  drop the fraction toward zero, and `#NUM!` outside `i64`. Lossless widening
  between integer types uses `From`; a fallible narrowing that the caller can
  handle uses `TryFrom`.
- **Division of signed integers names its rounding.** `/` and `%` round toward
  zero, so `-1 / 2` is 0. Where a number can be negative, use `div_euclid` and
  `rem_euclid`; `%` on signed numbers is denied for that reason. Unsigned
  numbers take plain `/` and `%`.
- **Names are words.** No one-letter names except `i`, `j` and `k` as
  counters in sort and matrix code, and no abbreviations from the list in
  `.clippy.toml` (`idx`, `buf`, `val`, `len`, ...). Blocks nest at most four
  deep inside a function, and a function takes at most one `bool`: a second
  flag becomes an enum that names the choice.
- **No `std` `HashMap`, `HashSet`, `LinkedList` or `DefaultHasher`.** Use
  `FxHashMap`, `FxHashSet` and `FxHasher` from `rustc-hash` where a hash is
  justified. No result may depend on a hash or on the order of a map. A float
  goes into a key of several values as a `NumberKey`, never as its `u64`: rows
  of small whole numbers then share few hashes. Keys that are
  dense indices (rows, pool ids, formula slots) go in a `Vec` or a bitset
  instead, like `PoolIdStamps` in `query.rs`.
- **No `Mutex` or `RwLock`.** WASM has one thread; use `Cell` or `RefCell`.
- **No `print!`, `println!`, `eprint!`, `eprintln!` or `dbg!`.** The engine
  reports through return values that the TypeScript side turns into errors.
- **Handle the empty case where it shows.** Prefer `if let`, `let ... else`,
  `?` or `unwrap_or_default`. Use `unwrap_or` only when the fallback is the
  right value for that case, and say why in a comment when it is not obvious.
  `clippy::or_fun_call` catches fallbacks that are computed eagerly.
- **List enum arms.** A `_ =>` arm on one of our enums hides the new variant
  that should have been handled. Name the variants, even when several share a
  body: `Value::Number(_) | Value::Bool(_) | Value::Blank => ...`. The
  exception is a match that picks a few of the hundreds of `Func` or DAX
  `Function` variants and passes the rest on: it takes `_` with
  `#[expect(clippy::wildcard_enum_match_arm, reason = "...")]`.
- **No shadowing that reuses a value.** `let range = range.clamp(..)` hides the
  unclamped value from the next reader; give the new value its own name.
- **Document what is shared, when the name can't.** An item visible outside
  its module has a doc comment that says what it is for and what it expects,
  unless its name says both: a variant `Lt` or a field `name` needs none.
  `missing_docs` is off for that reason. See [Comments](#comments).
- **Short functions, few arguments.** At most 75 lines, and seven arguments as
  a last resort. Two values of one type side by side are easily swapped: a
  position is a `CellPos`, a rectangle an `Area`. Never pack them into an array
  or a tuple to have fewer. Group arguments that travel together into a
  struct (`EvalPass` is one). For a hot function, splitting can change what
  LLVM and wasm-opt inline and grow the binary; if a split costs speed or
  size, keep the function whole with
  `#[expect(clippy::too_many_lines, reason = "...")]` and the measurement.
- **Small values by value, large ones by reference.** Clippy warns when a
  `Copy` type over 32 bytes is passed by value, a type over 128 bytes is
  moved, or a stack frame or array grows past its limit.

## Performance conventions

Every change to code on an evaluation, load or edit path follows these. No WASM
function may exceed 75,000 bytes (JavaScriptCore stops optimizing functions near
100,000). Each engine module and the first load have a Brotli budget in
`scripts/size-budgets.json`: the size CI measured on develop when the budgets
were last set, plus a fixed headroom of 8,192 bytes. Pull requests share the
headroom. A pull request leaves the budgets alone and states its Brotli change
per module in its description. After each merge batch that used headroom, one
pull request sets every budget to develop's measured size plus the headroom
again, in a change of its own, and records the reason in the file's `reason`
field, so the headroom comes back before the next batch. A change that does not
fit even in a fresh headroom says why in its description and raises the
headroom in that reset.

- **Inline check, cold body.** Keep the common case a short test and move the
  rest to a separate function marked `#[cold]` and `#[inline(never)]`.
  `FormulaBits::insert` in `formula_slots.rs` grows its storage in `grow_to`,
  and `eval_volatile_family` in `eval/mod.rs` keeps `TODAY` and `RAND` out of
  the main evaluator.
- **Keep the `*_family` handlers out of line.** `eval_func_family` sends each
  group of functions to a `*_family` function marked `#[inline(never)]`, and
  the release build passes `--no-inline=*_family` to wasm-opt. This keeps
  `eval_ast` small enough for JavaScriptCore's optimizing tier. `eval_ast`
  itself does not inline `eval_func_family`: every operand of every formula
  recurses through `eval_ast`, so its frame should not carry the call
  routing. Don't inline them, and give a new group of functions its own
  family.
- **Nothing is formatted before the error branch.** No `format!`,
  `to_string` or message building on the success path. Build messages inside
  the cold function, or return a `FormulaError` and let the caller describe
  it.
- **Small results.** A `Result` or enum is as large as its largest variant.
  Box a rare large error or variant so the common case stays small.
- **Bound recursion with a counter.** Tree walks take a `depth` argument and
  return an error past the limit, as the evaluator does with
  `FORMULA_RECURSION_LIMIT`.
- **Reuse buffers.** Keep scratch `Vec`s in the pass or the store and
  `clear()` them, instead of allocating one per cell or per row.
- **No owning fields in hot nodes.** A `String`, `Vec` or `Rc` inside a tree
  node is an allocation and a pointer to chase on every visit. Prefer ids
  into a pool or a slice of the parent's storage. Changing the layout of a
  hot type is a design change: measure, prototype and post a note on #325
  first.
- **Kind and wrapper, rare large variants boxed.** When one variant is much
  larger than the others, box it so it doesn't widen every value.
- **Pin the size of hot types.** Put an `assert_size!` next to the definition
  of every hot type (`Value`, `Ast`, `FormulaError`, `FormulaId`, the LET slot
  type, the per-cell records of paged storage). The macro, in `lib.rs`, fails
  the build when the size changes; its two-target form covers types that hold
  a pointer:

  ```rust
  assert_size!(Ast, 24);
  assert_size!(Value, wasm32: 16, native: 24);
  ```

  A relation between two types or constants is a plain
  `const _: () = assert!(..., "message")`, like the one on `FormulaSlot`.

  A pull request that changes one of these sizes says why and shows the gate.
- **`u32` index types with a niche.** Give each kind of id (formulas, sheets,
  pool strings) its own `u32` type that leaves one value unused, so
  `Option<Id>` stays four bytes and ids of different kinds cannot be mixed up.
- **Inline-capacity lists from measurements.** Choose the inline size of a
  small list from measured lengths and write them in a comment (for example
  "p90: 2 arguments").
- **`dyn` only on cold paths.** Hot code takes generics or `impl Fn`; trait
  objects are for callbacks that run rarely, where code size matters more.
- **Build searchers once.** Compile a pattern (regular expression, wildcard
  matcher) once per range or per formula, not once per cell.
- **Index loops aren't slower.** The engine without its 2,621 bounds checks
  took the same time over ranges, so write the loop that reads best.
- **Compare lengths before `zip`.** It stops at the shorter list without an
  error, which makes a missing value a wrong result. A function that pairs two
  lists gets a line in `paired_lists_of_different_length_are_an_error`.
- **Results go through `Value::number`.** It makes `-0.0`, which `sum()` over
  no floats gives, a plain zero.

## Review rules

No tool sees these; review holds every change to them. They add to the lint
policy and the performance conventions above, which still apply.

- **Modes are one enum.** Behaviour with modes or phases is one `enum` whose
  variants carry only the data valid in them, and one `step` function that
  moves between them. Booleans and `Option`s whose combinations encode the
  mode let impossible combinations exist and hide which ones matter.
- **Branch in the parent, compute in the leaves.** When a function splits,
  the `if` and `match` decisions stay in the parent, which owns the state;
  the helpers do straight-line work and return what should change. The
  reader then sees every decision in one place.
- **Hot loops in free functions.** A hot loop lives in a function that takes
  slices and primitives rather than `&self`. The compiler then needn't prove
  that fields stay unchanged across iterations, and the reader sees every
  input in the signature.
- **The simplest return type that fits.** Prefer `()` to `bool`, `bool` to an
  integer, an integer to `Option`, and `Option` to `Result`. Each step adds
  a case that every caller must handle.
- **Arguments that cannot be swapped.** A function takes at most one argument
  of each type that could be mixed up: a row and a column, both `u32`, travel
  as a named struct. An optional input is a named field, not a positional
  `Option`. Callbacks go last.
- **A sheet is a `SheetHandle`.** Inside the engine a sheet travels as a
  `SheetHandle`, never as a bare integer, and the per-sheet vectors index by
  it; a tab position is a `usize`. An export takes the handle as the `u32`
  JavaScript holds, named `sheet`, and converts it once, in its first line:
  `let handle = SheetHandle::from_raw(sheet);`. Results, packed keys and
  transfer bytes write `handle.raw()`. A handle from the host may name no
  live sheet: ask `is_live` before indexing with it.
- **Options are spelled out.** Build a configuration struct with every field
  named at the call site. `..Default::default()` hides the fields whose
  default could change behaviour without anyone noticing.
- **Names.**
  - Words, not abbreviations.
  - The most significant word first, qualifiers and units last
    (`row_count_max`, `width_px`), so related names sort and align together.
  - An index (from 0), a count (from 1) and a size (a count times a unit)
    are different words, converted only by those rules.
  - A helper is named after its caller: `parse` calls `parse_digits`.
  - Related names have equal length where the language allows (`source` and
    `target`), so paired lines align.
  - A name means one thing across the crate.
- **A limit on everything.** Every loop over external data has a bound,
  every recursion a depth counter (as in "Bound recursion" above), and every
  cache a bound in entries and in bytes.
- **Assertions document the code and run.**
  - `debug_assert!` with a message for arguments, return values and
    invariants: both what must hold and what must not.
  - One condition per assertion, so a failure names the one that broke.
  - An implication is `if a { debug_assert!(b, "...") }`.
  - A relation between constants is `const _: () = assert!(...)`, checked at
    compile time.
  - Release code never panics: these checks are debug-only or compile-time,
    and errors stay `Result` or `FormulaError`.
- **Comments give the reason.** [Comments](#comments) has the rule. Every
  `expect` gives its reason. A test's name says what it checks; a doc comment
  on a test says only what the name can't, such as where its expected values
  come from.
- **Every dependency names its user.** Each entry in a `Cargo.toml`
  dependency table has a comment naming the module that uses it.

## Comments

The [comment rule](../../CONTRIBUTING.md#comments) covers every language in the
repo: a comment gives the reason for the approach, its payoff and tradeoff, the
alternative rejected, the invariant relied on, or the measurement behind it.
It never narrates the code, tells its history or a bug's story, or justifies
something else. In Rust it also covers `#[expect]` reasons and the `// SAFETY:`
argument of an `unsafe` block.

Good: the choice is not obvious, and the comment gives the alternative and the
measurement that rejected it (`StringStorage::intern` in `types.rs`):

```rust
/// Interns `text`. It repeats the lookup of [`Self::find`] instead of
/// calling a shared helper: a shared helper made a 100,000-row sparse
/// page write 10% slower in WASM (36.7 to 40.4 ms).
pub(crate) fn intern(&mut self, text: &str) -> u32 {
```

Bad: "as before" points at code that no longer exists. Say what the order is
for: "Columns are read in the order the host asks for, which is the order
paged storage loads them in."

```rust
/// … Columns are read in the order asked for, as before, so paged storage
/// sees the same page accesses.
```

Bad: each doc restates the variant's name. Leave them out.

```rust
/// Not equal to.
Neq,
/// Less than.
Lt,
```

## Measuring

A change that touches evaluation passes the formula gate on Linux and on the
Mac: two A/B rounds and one A/A round of seven pairs per row (see
[CONTRIBUTING.md](../../CONTRIBUTING.md)). The pull request lists the gate
results, the Brotli size of the primary module and of each engine family, and
the largest function sizes. Changes to `unsafe` or to the layout of a hot type
also report native instruction counts on Linux (the Mac has no counter).

`bun run build` in `packages/wasm` writes two outputs. `pkg-full` is the whole
engine as `wasm-pack` builds it, with function names. `pkg` is what ships:
`wasm-split` cuts `pkg-full` into the primary module,
`pkg/sheetwrite_wasm_bg.wasm`, and one module per family in `pkg/families/`.
Compare names and code on `pkg-full`, and sizes on the primary module and each
family.

A change that should not alter generated code (renames, types, docs,
attributes, visibility) can skip the gate when it is shown to be
code-neutral. Build before and after, then compare the whole engine:

```bash
bun scripts/wasm-compare.ts <before>/pkg-full/sheetwrite_wasm_bg.wasm <after>/pkg-full/sheetwrite_wasm_bg.wasm
```

It passes when the code section is byte-identical and the data section keeps
its length: the only data bytes that may differ are the line and column
numbers of panic locations, which move with source lines. Put its output in
the pull request. Any other difference goes through the gate.

A change that only moves Rust items into other modules or files is never
byte-identical. rustc numbers functions and lays out constants by module path,
and each new file adds its name to the panic locations. Such a move can skip
the gate when it runs the same code. The check pairs functions by name, so it
reads `pkg-full`:

```bash
bun scripts/wasm-compare.ts --relocations --module calc::parser=calc <before>/pkg-full/sheetwrite_wasm_bg.wasm <after>/pkg-full/sheetwrite_wasm_bg.wasm
```

`--module` names each module that the move created, with the module its items
came from. The check pairs functions by name. It passes when each pair has the
same instructions apart from function numbers and data addresses, and when the
only data that no constant explains is panic-location file names and zero
padding. Put its output and a raw and Brotli size table of the primary module
and each family in the pull request.
