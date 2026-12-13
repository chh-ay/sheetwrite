---
"@sheetwrite/core": minor
"@sheetwrite/react": minor
"@sheetwrite/vue": minor
"@sheetwrite/svelte": minor
---

The stylesheet's tokens come in tiers. Every space and corner is a step of one unit, `--sheetwrite-unit` (4 px at a 13 px font): spaces of 2 to 24 px and corners of 2, 4, 6 and 8 px by role (marks, controls, frames and overlays: dialogs and menus are 8 px, where they were up to 19), with controls at the targets (24 px compact, 32 px standard). The type scale has named steps (11, 12, 13, 14 and 16 px at a 13 px body) and weights, every colour role has its hover, pressed, selected, on and disabled state, and the dark theme mixes the states stronger. Elevations are a contact shadow, an ambient one and a faint ring.

Breaking, for hosts that set the CSS inputs (the framework packages re-export core's stylesheets):

| 0.7 | 0.8.0 |
| --- | --- |
| `--sheetwrite-py`, `--sheetwrite-px` | `--sheetwrite-unit`; `data-density="compact"` for 24 px controls |
| `--sheetwrite-radius-policy` | `--sheetwrite-radius-scale`, or `--sheetwrite-radius-mark`, `-control`, `-frame`, `-overlay` |
| `--sheetwrite-type-ratio` | nothing: fixed steps from `--sheetwrite-font-size` |
| `data-size="sm"` | `data-density="compact"` |
| `--sheetwrite-space-1`…`-8`, `--sheetwrite-inset` | `--sheetwrite-space-xs`, `-sm`, `-md`, `-lg`, `-2xl`, `-3xl` |
| `--sheetwrite-text-xs`…`-xl`, `--sheetwrite-line-height` | `--sheetwrite-text-caption`, `-label`, `-body`, `-subtitle`, `-title`, `--sheetwrite-leading-tight` |
| `--sheetwrite-control-height`, `--sheetwrite-chip-min`, `--sheetwrite-check-size` | `--sheetwrite-size-control`, `--sheetwrite-size-compact`, `--sheetwrite-size-check` |
| `--sheetwrite-color-ink`, `-line`, `-raised`, `-muted` | `--sheetwrite-color-text`, `-border-subtle`, `-surface-subtle`, `-text-tertiary` |
| `--sheetwrite-color-hover`, `-active`, `-selected`, `-pressed` | `--sheetwrite-color-fill-hover`, `-fill-pressed`, `-fill-selected`, `-fill-on` |
| `--sheetwrite-color-edge`, `-edge-hover`, `-disabled` | `--sheetwrite-color-border-strong`, `-border-strong-hover`, `-border-disabled` |
| `--sheetwrite-color-on-accent`, `-on-danger`, `-danger-ink`, `-accent-active` | `--sheetwrite-color-text-on-accent`, `-text-on-danger`, `-text-danger`, `-accent-pressed` |
| `--sheetwrite-shadow-sm`, `-md`, `-lg`, `--sheetwrite-ease` | `--sheetwrite-elevation-1`, `-2`, `-3`, `--sheetwrite-ease-standard` |

The upgrade guide has the full table and an example.
