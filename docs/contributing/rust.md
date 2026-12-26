# Rust code

These rules cover everything in `crates/`. The engine is the reason people pick
Sheetwrite, so speed, code size and predictable failure come before
convenience. The decision behind them is on #325.

## How this code stays coherent

One idea has one form in all crates: one name, one owner, one way to be
refused. With two forms, a repair reaches only one of them, and every reader has
to know both.

**Look before you write.** Before you write a helper, a type, an error, a
limit, a cache or a reader, search for the one that exists. Use it. If it
doesn't fit, change it for everybody who uses it. Never put a second one beside
it. These are the ones you will need most:

| You need | Take | Where |
| --- | --- | --- |
| a place in a sheet | `CellPos`, `Area`; with its sheet, `SheetArea` | `base/src/area.rs`, `document/src/sheet_area.rs` |
| a number in another type | a function that names its rule, such as `u32_from_usize` | `base/src/number_conversion.rs` |
| to refuse a change | `ChangeRefusal` inside, `Problem` for the user | `document/src/change.rs`, `document/src/problem.rs` |
| a limit | a public constant on the type it limits, such as `Areas::COUNT_MAX` | `document/src/areas.rs` |
| to remember a result | a cache that belongs to its reader and compares `values_revision`, so that no writer has to clear it, as `NumberTexts` does. Never a `static` | `engine/src/query/find/number_texts.rs` |
| to write XML | `OpenTag` | `xlsx/src/xml/writer.rs` |
| to test formulas | a table of cases for `assert_formulas` | `engine/src/tests/support.rs` |

**Where new code goes.** Take the first crate that knows enough for it:

| Crate | Is for | Doesn't belong in it |
| --- | --- | --- |
| `base` | cells, places, errors, numbers and names, as all crates mean them | anything that knows a workbook |
| `delimited` | CSV and TSV as a stream of fields | cells and types of values |
| `document` | what a workbook contains, its edits and their undo | reading or calculating formulas |
| `xlsx` | Excel files: ZIP, XML and what they hold | the engine |
| `queries` | running the steps of a query | cells and formulas |
| `history` | comparing two versions | undo |
| `engine` | storing cells, calculating, and the workbook that joins it all | the bytes of a file format |
| `wasm`, `wasm-queries`, `wasm-history` | the exports to JavaScript: they convert and call | decisions, limits, rules |
| `command-line` | the `sheetwrite` program | its own idea of what a formula means |

Only the three `wasm` crates know JavaScript. All others build and test as plain
Rust libraries: don't shape a type or a limit in them after what a page sends or
stores. Inside a crate, a subject has one place: `x.rs` says what it is for, and
its parts are in `x/`.

**What a pull request deletes.** New code replaces the old way: move all its
callers, then delete it with its tests and comments, in the same pull request.
If the product code grows, the description says in one sentence why it must.

**When a check is wrong.** Write what you would write without the check. If a
check then demands code that nobody would write, the check is at fault. Neither
obey it nor trick it: change the check in the same pull request, and say why in
one sentence.

```rust
std::str::from_utf8(bytes).ok().ok_or(JsonError) // hides a dropped error from a lint
std::str::from_utf8(bytes).map_err(|_| JsonError) // says that it is dropped
```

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
- **Lint counts only go down.** Lints that still have violations are set to
  `warn`, and `scripts/rust-lint-baseline.json` holds their count per crate. The
  check fails when a count rises, so a new warning fails CI like an error: fix
  it, or give the item an `expect` with a measured reason. Pull requests don't
  edit the baseline, so two of them never conflict in it; each lists the counts
  it lowers in its description. After each batch of merges, one pull request
  runs `bun scripts/rust-lint.ts --update` to record the lower counts.
- **Deny once clean.** When a lint reaches zero in all crates, set it to
  `deny` in the workspace table. The lint groups and every lint without warnings
  are denied already.
- **Builds have no warnings.** CI builds the packages and runs the Rust tests
  with `RUSTFLAGS="-D warnings"`, so any compiler warning fails the pull
  request.
- **Crates and modules keep their layers.** `scripts/check-crate-dependencies.ts`
  lists the crates each crate may depend on, and which crates may use a
  JavaScript binding such as `wasm-bindgen`. A new crate adds its row. Inside a
  crate, modules that depend on each other in a circle can't be read, tested or
  replaced alone, so a cycle may only shrink. `scripts/rust-module-cycles.json`
  lists today's cycles and who uses whom in them. The check names the lines
  that pull another module in, or that add a use between two modules already
  there. Pass what a lower module needs into it instead of naming the higher one,
  and move what both need down; never copy it.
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
- **File and module shape.** The same check reads every `.rs` file in
  `crates/`. A source file aims for 800 lines without its `#[cfg(test)]`
  code (the check lists the files over it) and may not pass 1,500. Tests live
  in a sibling `tests.rs` or `<module>_tests.rs`, and a test file may not pass
  1,000 lines. A module with two or more `x_*.rs` parts beside `x.rs` moves
  into an `x/` folder. The files that break these rules are listed in
  `scripts/rust-shape-exceptions.json`, each with a ceiling that `--update`
  lowers. Before adding code to a file over its cap, move a part of it into its
  own module, in a commit of its own. A pull request may raise a ceiling by
  hand, with one sentence that says why the simpler shape needs it.
- **Exports.** Group what a module hands out in one `pub use` with braces, and
  hand out only what a caller outside needs. Imports have one `use` for each
  module too.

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

**Never build the engine incrementally.** Outside CI, mbx by default does that
for a workspace crate it has seen change. An incremental release build is a
different program from the one CI publishes: it ran lookups and iterative
finance up to 2.5 times slower, so benchmark results from it are wrong.
`learned_incremental = false` turns that off for every build. The engine builds
(`build-rust` in `scripts/workspace-tooling.ts` and the package builds through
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

- **What can go wrong is handled; what can't says why.** Whatever depends on a
  file, on typed text, on a formula's arguments, on a size that a user can
  choose or on the app's data returns a `Result`, a `FormulaError` or an
  `Option`. A panic there would stop the whole engine. What only our own code
  decides is a plain index, or `expect` with the reason: "the header row was
  read above", not "header missing". Our own mistake stops with a message. Never
  turn it into a quiet `unwrap_or_default()`, and never let `?` turn it into
  `None`: both hide it behind a wrong result. `unwrap` and `panic!` are for
  tests.

  ```rust
  /// `id` is of a text cell of this load.
  pub(crate) fn text_of(&self, id: u32) -> &str {
      self.strings
          .get(id)
          .expect("`text` gave the id, and a load drops no text")
  }
  ```

  An edit that returns a `Result` anyway and has written nothing yet returns
  `ChangeRefusal::Fault` instead. It does so after a write too, if the caller
  takes back what was written. Otherwise it stops.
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
  instead, like `PoolIdStamps` in `query/distinct.rs`.
- **No `Mutex` or `RwLock`.** WASM has one thread; use `Cell` or `RefCell`.
- **No `print!`, `println!`, `eprint!`, `eprintln!` or `dbg!`.** A library
  reports through what it returns.
- **Handle the empty case where it shows.** Where a value may really be missing,
  prefer `if let`, `let ... else` or `?`. Use `unwrap_or` and
  `unwrap_or_default` only when the fallback is the right value for that case,
  and say why in a comment when it is not obvious.
  `clippy::or_fun_call` catches fallbacks that are computed eagerly.
- **Let the compiler ask.** A `_ =>` arm on one of our enums hides the new
  variant that should have been handled. Name the variants, even when several
  share a body: `Value::Number(_) | Value::Bool(_) | Value::Blank => ...`. The
  exception is a match that picks a few of the hundreds of `Func` or DAX
  `Function` variants and passes the rest on: it takes `_` with
  `#[expect(clippy::wildcard_enum_match_arm, reason = "...")]`.

  Take a struct apart without `..` wherever every field matters: in copying,
  comparing, storing and undoing. A new field then doesn't compile until
  somebody decides what happens to it. A field that doesn't count is named, too:
  `filters: _`. From `Style::with`:

  ```rust
  let Self { number_format, font, fill, borders, alignment, protection } = change;
  ```
- **No shadowing that reuses a value.** `let range = range.clamp(..)` hides the
  unclamped value from the next reader; give the new value its own name.
- **Document what is shared, when the name can't.** An item visible outside
  its module has a doc comment that says what it is for and what it expects,
  unless its name says both: a variant `Lt` or a field `name` needs none.
  `missing_docs` is off for that reason. See [Comments](#comments).
- **Short functions, few arguments.** At most 75 lines, and seven arguments as
  a last resort; an export to JavaScript in the `wasm` crates may take more.
  Two values of one type side by side are easily swapped, and it still compiles:
  a position is a `CellPos`, a rectangle an `Area`. Never pack them into an array
  or a tuple to have fewer. Group arguments that travel together into a
  struct (`EvalPass` is one). For a hot function, splitting can change what
  LLVM and wasm-opt inline and grow the binary; if a split costs speed or
  size, keep the function whole with
  `#[expect(clippy::too_many_lines, reason = "...")]` and the measurement.

## Performance conventions

Every change to code on an evaluation, load or edit path follows these. No WASM
function may exceed 75,000 bytes (JavaScriptCore stops optimizing functions near
100,000). Each engine module and the first load have a Brotli budget in
`scripts/size-budgets.json`: the size CI measured on develop when the budgets
were last set, plus a fixed headroom of 8,192 bytes. Pull requests share the
headroom, and each states its Brotli change per module in its description. A pull
request that breaks a budget raises that one by its own need, and says in the
description and in the file's `reason` what the bytes buy. The simpler shape is
worth a few kilobytes. A budget with more than the headroom of room goes down
whenever the file is touched, so that a saving stays saved.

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
- **How deep it goes is not up to the user's data.** Inside one formula,
  recursion takes a `depth` argument and returns an error past the limit, as the
  evaluator does with `FORMULA_RECURSION_LIMIT`. A walk over cells, or over
  formulas or names that read each other, keeps its own stack, because a
  workbook can chain any number of them. `store/names/order.rs` does:

  ```rust
  steps.push(Step::Enter(root));
  while let Some(step) = steps.pop() {
  ```
- **Look for the square.** A search from each position, a list for each pair or
  a question to the whole sheet for each cell is fast in a test and stops a
  large workbook. Count the work at n, 2n and 4n: it should double, not
  quadruple. A square is fine where a limit keeps it small: `Areas` compares
  each pair of areas and allows 1,024 of them.
- **Every loop and cache has a bound.** A loop over data from outside has one,
  and a cache has one in entries and in bytes.
- **Reuse buffers.** Keep scratch `Vec`s in the pass and `clear()` them, instead
  of allocating one per cell or per row.
- **No owning fields in hot nodes.** A `String`, `Vec` or `Rc` inside a tree
  node is an allocation and a pointer to chase on every visit. Prefer ids
  into a pool or a slice of the parent's storage. Before you change the layout
  of a hot type, measure, and show it in the pull request.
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

- **A rule that callers must remember belongs in the type.** Keep the fields
  private and give one function that reads or writes them. `pub(crate)` isn't
  private: it opens a field to the whole crate. `running` in `EditState` is
  private, so only its own functions say what runs on the store.
- **A check returns a proof.** The function that writes takes a type that only
  the check can make. An edit that forgets to ask the locks then doesn't
  compile. The one other way to an `AllowedChange` is named after its reason:
  `confirmed`, for what the server has accepted.

  ```rust
  fn make(&mut self, changes: Vec<Change>) // the caller must remember to ask first
  fn make(&mut self, changes: Vec<AllowedChange>) // the caller has asked
  ```

  One proof answers one question: cells whose format may change
  (`RestylableCells`) are not cells whose content may change (`OpenCells`).
- **One question, one function.** Whether something may happen and what happens
  then come from the same function, and nobody answers that question a second
  time. `check_changes` and the edit itself both ask `checked`, so the two can't
  drift apart.
- **Check and reserve first, then write.** After the first write nothing may
  fail, or everything written so far is taken back. Before it, save what an undo
  needs, with everything that changes along. In `changes_in_steps.rs`,
  shortened:

  ```rust
  let checked = self.store.checked(&side_by_side, UnsavedLimit::OfWholeEdit)?;
  self.store.grow_for(&checked)?;
  let before = self.store.changes_back(&checked)?;
  self.store.write_checked(&checked, self.revision)?; // reserves, then writes
  ```
- **Modes are one enum.** Behaviour with modes or phases is one `enum` whose
  variants carry only the data valid in them, changed in one place:
  `Fraction::step` in `format_code/accepted.rs`, or the functions of `EditState`
  for `Running`. Booleans and `Option`s whose combinations encode the mode let
  impossible combinations exist and hide which ones matter.
- **A return type says why.** `bool` and `Option` are for a question with one
  plain answer: `can_undo`, or the text of a cell that may have none. If a
  caller could ask "why not?", return an enum or a `Result` that names the
  reason. Otherwise the caller guesses, and shows the user a guess.

  ```rust
  fn grow_sheets(&mut self, room: &NeededRoom<'_>) -> bool // too far away, or no memory?
  fn grow_sheets(&mut self, room: &NeededRoom<'_>) -> Result<(), NoRoom> // says which
  ```
- **A sheet is a `SheetHandle`.** Inside the engine a sheet travels as a
  `SheetHandle`, never as a bare integer, and the per-sheet vectors index by
  it; a tab position is a `usize`. An export takes the handle as the `u32`
  JavaScript holds, named `sheet`, and converts it once, in its first line:
  `let handle = SheetHandle::from_raw(sheet);`. Results, packed keys and
  transfer bytes write `handle.raw()`. A handle from the host may name no
  live sheet: ask `is_live` before indexing with it.
- **Options are spelled out** where a new field could change behaviour without
  anyone noticing: name every field instead of `..Default::default()`. The short
  form is right where "not set" is the meaning, as in a change of a style.
- **Names.**
  - The most significant word first, qualifiers and units last
    (`row_count_max`, `width_px`), so related names sort and align together.
  - An index (from 0), a count (from 1) and a size (a count times a unit)
    are different words, converted only by those rules.
  - A name means one thing in all crates.
- **`assert!` where a wrong value would be written or shown.** Stopping is
  better than saving a wrong workbook. `debug_assert!` isn't in the release
  build, so it guards nothing there. Use it only in a hot loop, and say what the
  `assert!` cost. Older ones change when somebody works on their function. One
  condition per assertion, so a failure names the one that broke; an implication
  is `if a { assert!(b, "...") }`. From `made_changes.rs`:

  ```rust
  let is_written = cells.write_style(row, column, style, revision);
  assert!(is_written, "room for the style is reserved");
  ```
- **A dependency says what it is for,** in a comment above its entry in
  `Cargo.toml`, so that somebody can tell when it is no longer needed.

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
