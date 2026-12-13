---
"@sheetwrite/core": minor
---

The shared controls take the token tiers' states. A button is a quiet outline on a slightly raised face, with medium-weight text and distinct hover and pressed fills; primary and danger buttons darken on hover and press. Fields and selects keep a 3:1 bottom edge under a lighter frame. A pressed toggle, a selected segment or a selected chip shows the accent tint and ink with one accent hairline, so it no longer looks like the focus ring. Disabled controls take the disabled colours instead of fading to half opacity, so a disabled primary button still reads as a button. Menu and list rows are 28 px (24 compact, the target on touch).

Hosts can restyle one component through its hooks: `--sheetwrite-button-*` (height, padding, radius, background and its states, border, text), `--sheetwrite-button-primary-*`, `--sheetwrite-input-*`, `--sheetwrite-checkbox-size` and `-radius`, and `--sheetwrite-menu-row-height`, `-radius` and `-padding`. `--sheetwrite-menu-disabled-opacity` now defaults to `1`: disabled context-menu rows take the disabled text colour, and a host that wants them faded as well sets it.
