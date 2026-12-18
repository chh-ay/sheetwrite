# Design

The grid, its ribbon and panes, and the website follow one design language.
Read this before you change any of them.

## Spacing

Most layouts that feel wrong use the same gap everywhere, so nothing groups.
Fix them by moving values in opposite directions: sections further apart,
sibling cards closer, card padding and page padding larger.

- Use one 4-point scale. The grid is dense: 4, 8, 12, 16, 24, 32. The site
  adds 48, 64, 96 and 128. Use 2, 6, 10, 20, 40 or 80 only for a measured
  optical fix.
- Name spacing by its role, not its size:
  - inside a component (icon to label, label to field): 4–8
  - related items (fields, list rows, sibling cards): 12–24
  - groups (form sections, blocks): 32–48
  - page sections on the site: 64–128, half on phones
- The space between groups is at least double the space inside them.
- A container's padding is at least the largest gap inside it.
- Separate with space first, then a background, then a border. Never two at
  once.

## Structure

- At most two levels of containers: a page and a card. Inside a card, use
  space, a divider or a small heading.
- Count the left edges. Fewer edges make a calmer screen.
- Max widths: body text 65ch (600–700 px), forms 400–560, dialogs 560, pages
  1200–1280. Sidebars have a fixed width of 240–280.
- Below 600 px: one column, 16 px side margins, a full-width main button and
  half the section spacing. Check every layout at 390, 768 and 1440.
- A nested corner's radius is the outer radius minus the padding between them.

## Components

- Tap targets are at least 44×44 px, with at least 8 px between them.
- Buttons are 32, 40 or 48 px tall; the grid may scale them down in
  proportion. Side padding is about double the vertical padding, and less on
  an icon's side than on the text's. A button next to an input has its
  height.
- Forms: one column, the label 4–8 above its field, 16–24 between fields,
  32–48 between groups, and the main button under the last field.
- Tables: text left, numbers right in tabular figures, and each header aligned
  like its column.
- One primary action per screen or dialog.
- Inside the grid, behave like Excel: the ribbon, dialogs and panes keep
  Excel's structure and names.
- Glyphs for commands come from the icon sheet ("Adding a glyph" in
  `CONTRIBUTING.md`). Symbols only the site uses live in the docs sprite.

## Visual design

- No decorative text, no copy that explains what nobody asked, and no slogans
  on pages people use to get something done.
- Dense is fine when the hierarchy is clear: blur the screen, and the first
  thing you see should be the most important.
- Every colour, shadow and gradient has a reason.
- Colour carries meaning, so taking away pills, stripes and boxes must not
  leave a grey page: a chip that becomes plain text keeps its colour. Every
  screen keeps some colour:
  - the brand green marks what you can act on and where you are: links, the
    current item, step numbers, the primary action and focus;
  - text that points into the sheet uses the sheet's own colours: a step
    that names B7 marks B7, and a step about a series uses that series'
    colour;
  - state uses the state colours (done, error, changed), as the colour of
    text or an icon first, and as a light tint only when an area needs it.
- Test with real content: the longest and shortest names, zero items and a
  thousand.
- Never use coloured side stripes, strikethrough, boxed or pill labels, a box
  around everything, generic fonts, or glow in light mode.

## Interaction

- The surface stays simple; complexity stays underneath.
- Secondary features appear when they are needed, not all at once.
- Every action gets immediate feedback.
- Animations keep their place: things enter from where they come from and
  leave toward where they go. Honour reduced motion.
- Everyday interactions stay quiet; a key moment may have some ceremony.
- Hover styles go under `@media (hover: hover)`.

## Copy

- Write like a person talking. One idea per sentence.
- Standard developer terms are fine. Our own internal names are not: name
  things the way Excel users know them.
- Don't explain internals to users; background work stays quiet.
- If you can cut 30%, cut it, then look again.
- Keep claims honest and checkable: no "N× faster", no "best".

## Product

- Working is the starting point, not the goal.
- Demos use the real product's interactions.
- First-run screens get several rounds of refinement.
