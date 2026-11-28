# 0.7.0 against 0.5.4 and 0.6.1

0.7.0 is the release commit `69359099e40313bd9aadcfd2d03229b802138c21`, measured on both machines with the same packages: built once on Linux, packed with `bun pm pack`, and installed in the same way on the Mac. 0.5.4 and 0.6.1 are the published npm packages. Every number below was measured for this comparison. None is reused from earlier captures, because those ran each release's own in-repo harness, not one script against the installed packages.

Raw samples: [`linux.json`](linux.json), [`mac.json`](mac.json). Script:
[`bench/src/version-comparison.ts`](../../src/version-comparison.ts).

| Measure | Engine | Linux 0.5.4 | Linux 0.6.1 | Linux 0.7.0 | Mac 0.5.4 | Mac 0.6.1 | Mac 0.7.0 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Formula recalculation, geomean time of the shared benchmark rows | default | 0.491 ms | 0.273 ms | 0.099 ms | 0.167 ms | 0.089 ms | 0.029 ms |
| Formula recalculation, geomean time of the shared benchmark rows | full | 0.485 ms | 0.278 ms | 0.101 ms | 0.168 ms | 0.089 ms | 0.029 ms |
| Retained memory, 100k formulas | default | 69.9 MiB | 53.4 MiB | 40.4 MiB | 66.3 MiB | 56.8 MiB | 50.1 MiB |
| Retained memory, 100k formulas | full | 67.7 MiB | 56.2 MiB | 34.5 MiB | 65.0 MiB | 63.8 MiB | 38.0 MiB |
| Peak memory, 100k formulas | default | 125.5 MiB | 151.6 MiB | 138.1 MiB | 151.0 MiB | 185.9 MiB | 177.5 MiB |
| Peak memory, 100k formulas | full | 116.1 MiB | 146.2 MiB | 117.0 MiB | 134.6 MiB | 161.0 MiB | 160.1 MiB |
| Engine download, Brotli | default | 263 KiB | 304 KiB | 389 KiB | 263 KiB | 304 KiB | 389 KiB |
| Engine download, Brotli | full | 349 KiB | 423 KiB | 557 KiB | 349 KiB | 423 KiB | 557 KiB |
| XLSX import | default | 3,562 ms | 3,488 ms | 2,272 ms | 1,238 ms | 1,149 ms | 736 ms |
| XLSX import | full | 3,536 ms | 3,472 ms | 2,233 ms | 1,225 ms | 1,148 ms | 747 ms |
| XLSX export | default | 1,995 ms | 1,763 ms | 1,454 ms | 609 ms | 520 ms | 438 ms |
| XLSX export | full | 1,994 ms | 1,755 ms | 1,465 ms | 611 ms | 514 ms | 445 ms |

Lower is better in every row. Compare versions within one machine; the two
machines are not compared with each other.

## Noise

A/A spread: for each version and engine, the median of the ABC rounds against
the median of the CBA rounds; the largest difference over versions and engines.

| Measure | Linux | Mac |
| --- | ---: | ---: |
| Recalculation geomean | 1.3% | 3.3% |
| Retained memory | 10.2% | 13.9% |
| Peak memory | 3.1% | 13.2% |
| XLSX import | 1.3% | 3.6% |
| XLSX export | 1.4% | 3.7% |

Differences smaller than the spread are not differences. On the Mac, that covers 0.7.0 against 0.6.1 for peak memory (both engines) and for default-engine retained memory. Every other 0.7.0 row is lower than 0.6.1 by more than the spread, except the engine download, which is 28% (default) and 32% (full) larger.

## Machines and method

- Linux: Intel Core i9-12900H, 20 logical CPUs, CachyOS kernel 7.3.0, Bun 1.4.4.
  Run under `bench-run --exclusive` (every benchmark slot and the quiet lock
  held, so no build or other benchmark ran), on all CPUs
  (`taskset -c 0-19`), as the release formula captures do.
- Mac: Apple M5 Pro, 15 logical CPUs, macOS 27.2, Bun 1.4.4. Run under the
  Mac timing lock (`<mac-quiet>`), with sleep prevented, so no other timing run overlapped.
- 8 rounds per machine. Each round runs every version and engine in fresh
  processes: versions 0.5.4, 0.6.1, 0.7.0 in even rounds and the reverse in odd
  rounds; engines default then full in even rounds, the reverse in odd rounds.
  Tables show the median over rounds.
- Every version is an npm install of `@sheetwrite/core`, `wasm`, `formulas` and
  `xlsx` in its own empty folder. The only per-version code
  is the setup call: `initSheetwrite(undefined, engine)` plus
  `registerXlsxBackends()` for 0.5.4 and 0.6.1,
  `initSheetwrite({ engine, addons: [xlsxAddon()] })` for 0.7.0. Each process
  checks it loaded the requested engine (`SUMSQ` computes only on the full
  engine) and records the engine's SHA-256.

**Formula recalculation.** Seven rows from the formula benchmark's topologies,
all through `SheetwriteStore.applyTransaction`. Each row builds its fixture
untimed, edits A1 three times as warm-up, then takes three samples per process;
a sample repeats the edit until 50 ms have passed (at least three edits) and
records the mean per edit. Every sample checks the recalculated value. The
table shows the geometric mean of the row medians. Per-row medians, in ms:

| Row | What the edit of A1 recalculates | Linux 0.5.4 | Linux 0.6.1 | Linux 0.7.0 | Mac 0.5.4 | Mac 0.6.1 | Mac 0.7.0 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| fan-out-100k (default) | 100,000 formulas `=$A$1+n` | 89.25 | 33.30 | 7.244 | 41.51 | 16.47 | 2.754 |
| chain-64 (default) | a 64-cell chain down column A | 0.1006 | 0.0433 | 0.0219 | 0.0328 | 0.0116 | 0.0061 |
| diamond-32 (default) | 32 levels of B/C branches joined in D | 0.1510 | 0.0571 | 0.0353 | 0.0523 | 0.0159 | 0.0105 |
| shared-range-10k (default) | 10,000 formulas `=SUM($A$1:$A$100)` | 10.20 | 4.418 | 1.290 | 3.390 | 1.299 | 0.4374 |
| distinct-range-10k (default) | 1 of 10,000 ten-row `SUM`s | 0.0444 | 0.0408 | 0.0078 | 0.0169 | 0.0155 | 0.0018 |
| closure-100k (default) | 1 of 100,000 B/C pairs | 0.0100 | 0.0081 | 0.0069 | 0.0026 | 0.0019 | 0.0017 |
| sum-100k (default) | one `=SUM(A1:A100000)` | 1.120 | 0.9515 | 0.2481 | 0.3329 | 0.3627 | 0.0649 |
| fan-out-100k (full) |  | 88.71 | 33.90 | 7.564 | 40.23 | 16.32 | 3.173 |
| chain-64 (full) |  | 0.1012 | 0.0439 | 0.0218 | 0.0326 | 0.0120 | 0.0061 |
| diamond-32 (full) |  | 0.1509 | 0.0581 | 0.0351 | 0.0522 | 0.0161 | 0.0106 |
| shared-range-10k (full) |  | 10.20 | 4.437 | 1.291 | 3.321 | 1.202 | 0.4417 |
| distinct-range-10k (full) |  | 0.0429 | 0.0431 | 0.0077 | 0.0184 | 0.0157 | 0.0018 |
| closure-100k (full) |  | 0.0099 | 0.0081 | 0.0070 | 0.0027 | 0.0020 | 0.0017 |
| sum-100k (full) |  | 1.075 | 0.9479 | 0.2645 | 0.3362 | 0.3645 | 0.0648 |

The chain and diamond rows use the formula benchmark's sizes (64 and 32): a
10,000-cell chain gives `#NUM!` in 0.6.1 at its recalculation depth limit.

**Memory.** A separate fresh process loads 100,000 formulas `=An+1` into a
100,000-row store, in 10,000-formula transactions (0.5.4's limit per
transaction). Retained is process RSS after the load minus RSS before it, both
after a forced GC, a 1,000 ms wait for the allocator to return freed pages and a second forced GC, with the store alive. Peak is the highest RSS during the load
minus RSS before it; a worker thread samples RSS every millisecond, because
Linux updates the kernel's max RSS lazily. Where the kernel max RSS is higher
and the load raised it, that value is used.

**Engine download.** Brotli quality 11 of the engine's `.wasm` plus every JS
file the package's browser entry imports (`loader-browser.mjs`,
`loader-state.mjs`, `pkg/sheetwrite_wasm.js`, `pkg/sheetwrite_wasm_factory.js`),
each compressed on its own. Raw sizes, the same on both machines:

| Engine | Part | 0.5.4 | 0.6.1 | 0.7.0 |
| --- | --- | ---: | ---: | ---: |
| default | `.wasm` raw | 882,494 B | 1,016,368 B | 1,213,502 B |
| default | `.wasm` Brotli | 257,126 B | 297,998 B | 389,695 B |
| default | JS raw | 84,894 B | 83,898 B | 71,873 B |
| default | JS Brotli | 12,577 B | 12,962 B | 8,725 B |
| full | `.wasm` raw | 1,165,254 B | 1,414,949 B | 1,765,928 B |
| full | `.wasm` Brotli | 345,105 B | 419,914 B | 561,408 B |
| full | JS raw | 85,207 B | 86,158 B | 77,788 B |
| full | JS Brotli | 12,650 B | 13,328 B | 9,168 B |

**XLSX.** A 50,000-row sheet with 6 columns: id and amount numbers, name and
region text, and two formula columns (`=Cn*2`, `=IF(Cn>500,"high","low")`;
100,000 formulas). Export times `toXlsxWorkbook(store.exportSnapshot())` from a
loaded store. Import times `fromXlsxWorkbook(bytes)` plus
`SheetwriteStore.fromSnapshot(snapshot)` and checks a formula value. Every
version imports the same file, the one 0.5.4 writes (1,720,161 bytes, SHA-256
`854a37ee…8025d`), so each reads the same bytes. One warm-up and three samples
per process; the process median, then the median over rounds.

## Rerun

```sh
# Per machine, in an empty folder: v0.5.4, v0.6.1 and v0.7.0 from npm
# (or v0.7.0 from `bun pm pack` of a commit's built packages).
bun bench/src/version-comparison.ts run --machine Linux --rounds 8 \
  --version 0.5.4=v0.5.4 --version 0.6.1=v0.6.1 --version 0.7.0=v0.7.0 \
  --commit 0.7.0=<sha> --output linux.json
# Linux: prefix with `<bench-run> --exclusive taskset -c 0-19`;
# Mac: prefix with `<mac-quiet> <name> caffeinate -dims` and use --machine Mac.
bun bench/src/version-comparison.ts report --input linux.json --input mac.json \
  --output table.md
```
