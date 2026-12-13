<!-- Delete every section that does not apply. One line or a short table per answer is enough. -->

## What and why

<!-- What changes for someone who uses Sheetwrite, in their terms: what they see, type or call, before and after. -->

Closes #
<!-- Or "Part of #". -->

## Excel behaviour

<!-- For a change that follows Excel: the Excel version, the steps or the formula, and Excel's result. Or link the Excel check file under docs/contributing/excel-checks/. -->

## Tests

<!-- Name each new test and confirm it fails before this change and passes after it. List the commands you ran. -->

### Test plan

<!-- Steps for what no test reaches (canvas paint, real keyboard or clipboard input, browser layout), and what the reviewer should see. -->

1.

## Speed

<!-- Engine, paint or input path, import/export or another hot path: the Linux formula gate table (median, largest row, any A/A and second A/B) or the relevant benchmark before and after, with the machine named. Otherwise: "None: not a hot path." -->

## Size

<!-- CI's Delivery Size change per package, in Brotli bytes, and any budget change with its reason. -->

## UI

<!-- Pictures from the `pr-assets` branch at 390 and 1440 px wide, light and dark, plus a close-up. The geometry checks run (control-fit, touch-targets, `test:ui-sweep`), and the keyboard and screen-reader behaviour. -->

## API

<!-- Public API changes and the `bun run api:check` result. A breaking change with its migration note. The changeset (`bunx changeset`), or why none is needed. -->

## Checklist

- [ ] `bun run typecheck` and `bun run lint`, plus `bun run lint:rust` for Rust
- [ ] The tests above, failing before and passing after
- [ ] Changeset added, or none needed
- [ ] Docs updated for user-visible changes

---

This repository is public, and this pull request stays in its history. Keep secrets and tokens, local paths, host and user names, and dates out of the title, body, commits and pictures.
