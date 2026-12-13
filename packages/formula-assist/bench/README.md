# Formula assist benchmarks

Three tools measure the predictor against the bar set on #801.

## Replay: keystrokes saved and wrong suggestions

`replay-cli.ts` types formulas key by key into the workbook they came from, after removing their cell:

```sh
bun packages/formula-assist/bench/replay-cli.ts                 # every committed development set
bun packages/formula-assist/bench/replay-cli.ts --set enron-dev-large-whole --per-signal
bun packages/formula-assist/bench/replay-cli.ts --set enron-dev --signals neighbours,syntax
```

The predictor follows the workbook's changes as it does in a grid: it counts the workbook's formulas before the first formula is typed, and clearing a formula's cell takes the formula out of that count before its edit opens, so no signal sees the formula it is to suggest.

The typist:

- presses Tab when the ghost text is a prefix of the rest of the formula;
- otherwise takes the leading words that agree with Ctrl+→, when that saves keys;
- takes the function list's first entry with Tab when it is the function being typed, as in Excel;
- otherwise types the next character.

The ghost shown is the one the formula bar would show: core's `shownSuggestion` decides.

| Metric | Meaning |
| --- | --- |
| Saved | 1 − keys ÷ characters of the formulas |
| Wrong | Shown suggestions that are not a prefix of the rest of the formula, ÷ all shown. A ghost that stays while the user types through it counts once. |
| Coverage | Formulas where a suggestion was taken |
| Accepted | Suggestions taken, ÷ shown |
| Shown per 100 keys | How often a suggestion appears: the "in the way" measure |

The row "Excel floor" uses no signal: only the function list, in core's order (see "Function frequency" below). `--signals` runs only the signals named. `--per-signal` adds each signal alone and the predictor without each one, which shows what each signal earns.

### Sets

| Set | What | Use |
| --- | --- | --- |
| `enron-dev` | 50 workbooks of the Enron sample (see `enron/README.md`) | Tune here |
| `enron-dev2` | 50 more, a burned held-out set | Tune here |
| `enron-dev-large` | 500 more, not committed: `enron/build.ts --dev-large` builds it. Run it with `--set enron-dev-large`. | Tune here |
| `enron-dev-large-whole` | The same 500 workbooks and formulas with all their cells, not committed: `enron/build.ts --dev-large-whole` builds it | Tune here |
| `enron-heldout` | 50 workbooks neither development set nor a burned draw holds | Gate only, never read while tuning |
| `enron-heldout-whole` | 50 whole workbooks no other set or draw holds, not committed: `enron/build.ts --held-out-whole` builds it | Measured once, never read while tuning |
| `conformance` | Every formula case of the conformance corpus, without the probes transcribed from Microsoft's examples | Regression floor |
| `fixtures` | Every formula of the XLSX fixtures | Wrong-suggestion ceiling |

`bench/bar.ts` holds the bar. `test/replay.test.ts` checks it in CI.

## Calibration: the confidence of each candidate

`calibrate.ts` asks every signal for its candidates at every key and counts how often each kind (signal and reason) is right:

```sh
bun packages/formula-assist/bench/calibrate.ts --write   # enron-dev, enron-dev2, enron-dev-large-whole, conformance and fixtures
```

The confidences in `src/calibration.ts` are the 95% lower bounds this prints, from the development sets only. `--write` writes that file. It needs `enron-dev-large-whole`, which `enron/build.ts --dev-large-whole` builds.

## Function frequency: the order of the function list

Tab takes the first entry of the function list, so its order decides what the list saves. Core lists the name typed in full first, then the functions workbooks call most often, then longer names, then A to Z. The counts are in `packages/core/src/function-frequency.ts`, which `function-frequency.ts` writes from the calls in the formulas the Enron development sets type:

```sh
bun packages/formula-assist/bench/function-frequency.ts --write   # enron-dev and enron-dev2
```

Run it again when those sets change. `--set` counts other development sets instead, such as `--set enron-dev --set enron-dev2 --set enron-dev-large` once `enron/build.ts --dev-large` has built the larger set. It never reads the held-out sets, and it counts no conformance or fixture formulas: those are test cases, not workbooks. Then rebuild core (`bun run build` in `packages/core`), since the replay runs the built package.

On the function list alone, with every function in the engine, the order moves the share of keystrokes saved as follows:

| Order | conformance | enron-dev | enron-dev2 |
| --- | ---: | ---: | ---: |
| Shorter names first, then A to Z (before) | 15.0% | 4.1% | 3.3% |
| Most called first, then A to Z | 14.5% | 7.8% | 5.5% |
| Most called first, then longer names, then A to Z (now) | 16.0% | 7.8% | 5.5% |

The conformance corpus types functions that workbooks rarely call far more often than workbooks do, so the counts alone cost it a little. Longer names first wins that back: Tab saves more keys on a longer name, and a shorter one is still first once typed in full. With all signals, conformance saves 16.3%.

## Latency: 4 ms per key on 100,000 rows

`latency.ts` opens 200 edits spread over a 100,000-row sheet and times opening each edit, every `suggest` call, and the formula bar's whole work per key (analysis, `suggest` and the ghost). Run it on a quiet core, away from builds:

```sh
bun packages/formula-assist/bench/latency.ts
```

It fails when the 95th percentile of either step reaches 4 ms. Report the two machines in separate tables and never compare them.
