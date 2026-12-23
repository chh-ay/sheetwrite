# UI sweep

The release gate's visual sweep: every built docs page and showcase, and the
spreadsheet's interactive states, captured at 390 (touch), 768 and 1440 px, in
light and dark, in Chromium and WebKit, each capture checked in the page. A
person still looks at the captures; the checks point at what to look at.

## Run it

```sh
bun install --frozen-lockfile
bunx playwright install chromium webkit
bun run build:packages
(cd docs && bun run build)

node scripts/ui-sweep/run.mjs                 # pages, then states
node scripts/ui-sweep/run.mjs states          # one phase
node scripts/ui-sweep/run.mjs pages --workers 8 --engines chromium
node scripts/ui-sweep/report.mjs              # summary of the logs
```

`run.mjs` starts this checkout's `scripts/serve-docs.ts` on a free port, runs
the phases against it and stops it. `SWEEP_PORT` asks for one port instead;
when something already listens there, `run.mjs` stops and names what holds it,
since the sweep would measure that server rather than this checkout's build.
`--reuse-server <port>` measures a server already running on that port on
purpose. Output goes to `test-results/ui-sweep/`
(`SWEEP_OUT`): one JSONL record per capture (`pages.jsonl`, `states.jsonl`,
`checks.jsonl`) and the images under `pages/` and `states/`. Run it on a
machine that may take a long browser job: the full matrix is about 14,000
page captures, roughly 30 minutes with 8 workers.

`--workers` (4 unset) is the number of browsers that run at once. The `pages`
and `checks` phases split the page list among them; the `states` phase shares
them out among its engine and width runs, and each browser of a run takes the
next flow and theme when it finishes one.

## Phases

| Phase | Script | What it captures |
|---|---|---|
| `pages` | `pages.mjs` | every built page, scrolled through so islands load, as a full-page JPEG up to 8,000 px |
| `states` | `states.mjs` | the flows in `FLOWS`: the site's menu and search, Conditional Formatting, tables, charts, pictures (one inserted through Insert › Pictures, its menu and Alt Text, failing when the picture loses its aspect ratio or shows no image, or its menu touches the window's edge, opens from a pointer with a row focused, or on touch covers the picture), alignment (with a Format Cells dropdown open), the cell's context menu, the circular-reference warning and the status bar that names the loop, right-to-left, Split, zoom, KeyTips, the touch dialogs, pivots, slicers and timelines, and `lists`: every panel and dialog that holds a list, with more rows than it shows; a PNG of the window and a crop of the open dialog, menu or panel |
| `checks` | `pages.mjs` with `SWEEP_CHECKS_ONLY=1` | the checks again on every page in Chromium, without captures, at the capture widths and at 320 and 375 px, small phones (`--widths 375` asks the other phases for 375) |

A state flow stops at its first step that fails and records it. For a step that
fails or whose state doesn't appear, the record's `shown` holds what the page
showed: the focus, the cell editor, the open dialogs, menus and panels, and
each grid's active cell and the cell the flow went to, with input and text.
`gate.mjs` prints it, and the shot of the failure is `<state>.failed-…png`, also
with `SWEEP_CHECKS_ONLY=1`. Add a flow by adding a function to `FLOWS` in
`states.mjs`: each step is `[name, action, wait for the state]`.

Every flow reaches every state on both engines at the three widths.
`report.mjs` lists every step that failed or did not reach its state, so a new
gap shows there first; capture such a step by hand with `probe.mjs` until the
flow or the product is fixed.

## In CI

The `UI Sweep` job of `ci.yml` runs the `states` phase and the `checks` phase
on the pages in `ci-pages.txt` (the showcases, the workbenches and the home
page), in Chromium at 320, 390, 768 and 1440, light and dark, and the `states` phase
again in WebKit at 390, for Safari's phone layout, with
`SWEEP_CHECKS_ONLY=1`, which records the checks without images. Then
`gate.mjs` fails the job on any finding, failed step or state not reached
that `known-findings.json` does not list. A page of the `checks` phase that
gives no result within 60 seconds gets a second try in a new browser,
which the job's log and a warning name with the step it was stuck in. A second
time it is recorded as failed, and the phase goes on with the next page. Run
the same on a machine:

```sh
export SWEEP_CHECKS_ONLY=1
node scripts/ui-sweep/run.mjs states checks --engines chromium --widths 320,390,768,1440 --pages scripts/ui-sweep/ci-pages.txt
node scripts/ui-sweep/gate.mjs
node scripts/ui-sweep/run.mjs states --engines webkit --widths 390 --pages scripts/ui-sweep/ci-pages.txt
node scripts/ui-sweep/gate.mjs states
```

Each entry of `known-findings.json` is a fault the sweep finds on `develop`
today: `where` (a page's address or `flow/state`, or `*` for every one),
`check`, `element` as the log names it, and `why`, one line on why it is
known. The entries are what CI's Chromium and WebKit on Linux find; another system's
fonts move a few labels, so a run there lists some findings of its own. The
job uploads its logs as `ui-sweep-*` artifacts. Remove an entry with the fix
that clears it; `gate.mjs` names the entries no longer found. A new entry needs a reason a reviewer accepts, never
a way to pass a regression.

## Checks

`hover_rule_checks` in `common.mjs` runs first on each page (not on an
overlay's subtree) and reports `hover-not-gated`: a style rule of any of the
page's stylesheets, the docs site's, the packages', generated ones and inline
`<style>` included, whose selector has `:hover` outside `@media (hover: hover)`
(or `any-hover`). A touch screen keeps `:hover` on what was tapped, so such a
look sticks after the tap. The finding names the rule by its selector and its
stylesheet's path.

`layout_checks` in `common.mjs` runs in the page and reports, per element:
clipped or vertically clipped text, a truncated control label, text that
spills out of a control, contrast under 3:1 (`low-contrast`) or under 4.5:1 for
small text, a large light surface in the dark theme (a filled control and a
dialog's preview of a cell's own colours are not surfaces), touch targets under
44 px on a coarse pointer (a positioned `::before` or `::after` and the label around a check count as hit area; inline
links and code are exempt), controls off the screen, covered by another
element or overlapping one. A control under an open popup, menu or dialog (a
collapsed ribbon group's popup included) is covered by design and not reported.
The site's own sticky bars (its header, a sidebar's brand) and the
spreadsheet's sticky bands as wide as their scroller (a panel's OK and
Cancel) cover what scrolls under them by design; inside one popup, panel or
dialog only such a band does. A control's position on screen, text at the
window's edge, what covers a control and what it overlaps count only the
part its clipping ancestors leave: a chart's control half out of the grid is
cut by the grid, not by the window, and a field half scrolled out of a panel
or a dialog's body is not covered by, and does not overlap, what lies past
its edge. A modal dialog or an open popover is in the top layer, which no
ancestor clips. An inline link that wraps overlaps only by its lines. The
sheet tab strip lays its scroll arrows and + over the inactive tabs scrolled
under them while it marks that end cut (and fades or covers it), and the
active tab's ⋯ button in that tab's end padding: both by design.
It also reports what a list or a control does when it runs out of room:

- `shorter-than-content`: a row or control shorter than the text and
  children it holds. A list that squeezes its rows instead of scrolling
  shows here.
- `rows-overlap`: two rows that follow each other in a list and overlap.
- `label-wraps`: a button, tab, radio, switch or segment whose short label
  breaks over two lines (a large ribbon button does by design).
- `control-taller-than-label`: a one-line control over 72 px tall.
- `active-tab-cut`: the selected tab (the active sheet's) shows less of
  its name than the lesser of its whole name and its first 8 characters.
  Sheet names are user data, which the truncation checks pass over, but the
  row should give way elsewhere (status text, progress) before it cuts the
  name that says where the reader is.
- `scroller-cuts-control`: a sideways scroller whose first screen ends
  inside a control, with no scroll button beside it and no faded edge (a
  `data-more` mark that names the end; code blocks and tables are exempt).
- `text-at-edge`: text flush against the window's edge.
- `cut-by-window`: text, a picture or a drawing partly past the window's
  side, outside any scroller; in a fixed layer (a dialog, a popover, a fixed
  bar), past its top or bottom too. A control past the edge is
  `control-off-screen`.
- `overlay-sliver`: an open dialog or popover as tall as the window that
  leaves a strip of page narrower than a quarter of the window beside it. It
  either covers the window or leaves a backdrop a reader takes for one.
- `clamped-label`: a heading, label, button or menu item cut by a line
  clamp.
- `label-clipped`: a heading, label, button or menu item whose text a
  clipping ancestor cuts, part shown and part hidden, where no scroller
  shows the rest.

The last two, and `truncated-label` and `clipped-text`, leave out user data:
table cells, grid cells, list options and the spreadsheet's rows, which can
hold text longer than any row shows.

`alignment_checks` in `alignment.mjs` runs after them and reports what is
out of line:

- `off-centre-in-row`: items of one line of a row whose vertical centres
  differ by more than 1 px. A row is a flex container laid out in a row or a
  grid with more than one column track; its lines are the items whose boxes,
  as laid out, overlap vertically. A row that centres its items
  (`align-items: center`) holds each item without an `align-self` of its
  own, and holds a text by its box: the font's ascent and descent and mixed
  line heights put glyphs a pixel or two off the box the row centres. Any
  other row holds only its painted items up to 64 px tall (badges, icons,
  controls), since text there aligns by its baseline. A wrapper that paints
  nothing and lays out a row of its own stands for its first item: a step's
  body for its button.
- `misaligned-in-column`: the first items of a column's lines whose left
  edges differ by more than 1 px and at most 16 px; a wider offset is a
  deliberate indent. A column is a flex column, a one-track grid, a block
  whose children are all blocks, or a wrapping flex row; a page's `main`,
  which lays out its sections, and a `<details>`, whose summary text follows
  its marker, are not. Items centred or set at the end (by `text-align`,
  `align-self`, `justify-self` or equal side gaps), art (`sw-art`, `__art`)
  and tables (a table's frame hangs out by its cells' padding) are left out,
  and right-to-left containers are skipped. A painted band that spans its
  container (a header over its divider) is not in a column with the text
  under it, so it is left out. The column rules:
  - Like with like: frames are compared with frames, and text with text.
  - A ghost control counts both ways: its box goes with the frames and its
    text with the text.
  - A menu or list row is measured by its frame, which it fills on hover and
    selection.
  - A decoration is a box that paints only one side's border, such as a rail
    or a divider that runs past a title. As an item it is a frame, so it is
    never compared with text. Inside an item it is measured by what it holds.
  - A list entry set in by its own margin or padding is a nested entry (a
    contents list's subsection), so its indent is deliberate.
  - A list set in under the text before it is indented on purpose. A heading
    set in from its list is still reported.
- `unequal-heights-in-group`: buttons, selects and one-line fields of one
  group (`role=group`, `toolbar`, `radiogroup` or `tablist`, a segmented
  control, a dialog's or panel's actions) on one line whose heights differ
  by more than 1 px.

Each item is measured by what it paints, not its hit area: a box with a
fill, a visible border, a mask or an image by its border box; an svg, image
or field by its box; anything else by the union of its glyphs (a Range over
each text node), its `::before` and `::after` (a delta's arrow, a status
dot) and what its children paint, so a transparent icon button counts as
its icon. A child collapsed to a pixel, such as a visually hidden label,
paints nothing and is left out. A painted `::before` or `::after` that is a
flex or grid item, such as a step's number badge, is an item of its own.
Each pseudo-element is measured by a stand-in span with its computed style,
put in its place only while it is measured. The ribbon, art, svg drawings,
the grid, code and tables are skipped. A finding names
both elements, by tag, class and accessible name, and the container.

Elements hidden by `[hidden]`, `inert`, a closed
`<details>` or a clipping ancestor are skipped. Each record also lists the
page's console errors, page errors and failed requests, and the theme the
site applied.

## Tools

- `sheet.mjs <out.png> <columns> <cell width> <image|caption[|top px]>…` composes captures into a contact sheet.
- `crop.mjs <in> <out> <x> <y> <width> <height> [scale]` enlarges part of a capture.
- `probe.mjs <engine> <width> <theme> <path> <ready button> <steps.mjs> <out.png>` opens one combination, runs a step module's default export and shoots the page, or the `clip` the module returns. `SWEEP_SITE` points it at another build, `SWEEP_DPR` sets the pixel ratio: run it against two servers for a pull request's before and after.
- `discover.mjs <path> <ready button> [reference] [sheet tab]` lists each ribbon tab's buttons, for writing flows.
