# Fast Rust builds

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
