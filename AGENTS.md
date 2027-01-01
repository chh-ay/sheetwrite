## Agent skills

### Issue tracker

Issues live in GitHub Issues on `chh-ay/sheetwrite` (via `gh`). See `docs/agents/issue-tracker.md`. Titles, labels and bodies follow `docs/agents/issue-format.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `triaged`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one root `GLOSSARY.md`. Design decisions are tracked as GitHub issues labelled `proposal`, not in `docs/adr/`. See `docs/agents/domain.md`.

### Rust code

Before changing any Rust crate (everything in `crates/`), read `docs/contributing/rust.md`: where code goes, how it stays coherent, the lint policy, the performance conventions and the review rules. Look for the existing helper, type, error, limit or cache before you write one, and never put a second one beside it. Check with `bun run lint:rust`.

### Naming

The public API is camelCase and internal TypeScript is snake_case. Read "Naming" in `CONTRIBUTING.md` before you name anything.

### Design

Before any change to the grid UI or the website, read `docs/contributing/design.md`: the spacing scale, layout, component and copy rules both follow.

### Command glyphs

A command that the toolbar, the ribbon, the context menu or the sheet tab menu shows needs its own glyph on the icon sheet, in the sheet's style. See "Adding a glyph" in `CONTRIBUTING.md`.

### Tests

Do not add a unit test the change does not need.

- Add a unit test only when it fails before your change and passes after it.
- When you add that test, write it first and watch it fail. Then change the code until it passes.
- Do not add a test that already passes on the old code.
- Before you add a test, name the behavior or contract it protects.
- Find the test that already owns that behavior and extend it, for example with a new row in its table. Do not add a near-duplicate next to it.
- Test one scenario at one layer: the strongest boundary that reaches it. Do not repeat it in the model, the controller and the grid.
- Do not add a test that pins wording, counts, file lists or internal call shapes.
- Do not add a test that mocks the function you changed and then asserts on that mock.
- Do not add a snapshot or a large fixture for a one-line fix.
- A change that no unit test can reach (canvas paint, real keyboard or clipboard input, browser layout) needs steps in the PR body under "Test plan". Do not add a test file that cannot run the changed code.

Test layout: TypeScript unit tests are in `packages/*/test` and run with `bun run test:unit` (`bun test`, no Jest). Rust tests are `#[test]` functions in the crates. Browser tests are in `test/browser` and run with `bun run test:browser` (Playwright).

### Priorities

When goals conflict, choose in this order:

1. **Speed and maintainability.** Make it fast, and keep the code simple to read and change. Don't trade one for the other without a measurement that shows the gain.
2. **Package size.** Report it in every PR, but a measured speed gain or simpler code is worth more bytes.
3. **Test count.** Keep only the tests the test rule above requires.

### This repo is public

Everything you push stays in public history, even after a later commit removes it: commits, PR titles and bodies, review comments, issue text, changesets and the `pr-assets` branch. Write each of them as if a stranger reads it.

Keep these out:

- Secrets, tokens and the contents of credential files.
- Paths into a home folder or a temp folder, machine names and private host names. Write repo-relative paths, and use `host.example` in tests.
- Session IDs, links to chats, and quotes from private sessions or chats.
- People's names tied to their plans or opinions, and private repos or branches.
- Quotes of, or citations to, internal guides and rules. Say what the code does and why, on its own terms.
- Handoff notes, raw evidence, logs and benchmark dumps. Summarize the measured numbers in the PR body.
- Generated media that nothing links to. Screenshots go on the `pr-assets` branch only, and the PR body links them.

Before you commit, check the staged diff:

```sh
git diff --cached | rg -n '/(Users|home)/|/private/var/|/tmp/|\.ts\.net|\.local\b'
```

Fix every match that is not a generic example. CI's `scripts/check-local-paths.ts` catches home-folder paths and the benchmark host names in tracked files, but not the rest of this list. Keep this file to generic patterns: never list a real user name or host name here.
