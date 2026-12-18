---
"@sheetwrite/core": patch
---

Menus, dialogs, panes and the ribbon space their parts on one 4-point scale: 4, 8, 12, 16, 24 and 32 px at the default unit. A control's side padding is 12 px, the space between an icon and its label 8 px, and a dialog's sides 24 px. The ribbon, the toolbar and the sheet tab bar take each space one step smaller (4, 4, 8, 12, 16, 24), and `--sheetwrite-unit` still scales every step together. A ribbon row's small buttons sit edge to edge, as in Excel. On a 320 px phone, a 12-hour time's fields in the date picker move under the Time label, and Format Cells' border buttons span the dialog, so neither runs past the screen's edge.

CSS that reads the derived space tokens gets the new values:

| Token | Before | Now |
| --- | --- | --- |
| `--sheetwrite-space-xs` | 4 px | 4 px |
| `--sheetwrite-space-sm` | 6 px | 8 px |
| `--sheetwrite-space-md` | 8 px | 12 px |
| `--sheetwrite-space-lg` | 12 px | 16 px |
| `--sheetwrite-space-xl` | 16 px | 24 px |
| `--sheetwrite-space-2xl` | 20 px | 32 px |
| `--sheetwrite-space-2xs` | 2 px | removed: use `--sheetwrite-space-xs` |
| `--sheetwrite-space-3xl` | 24 px | removed: use `--sheetwrite-space-xl` |

To keep a space you had, read the token that now holds its value: `-sm` for 8 px, `-md` for 12 px, `-lg` for 16 px, `-xl` for 24 px. Four role tokens read the same steps: `--sheetwrite-space-inside` (4 px), `--sheetwrite-space-related` (12 px), `--sheetwrite-space-inset` (16 px) and `--sheetwrite-space-group` (24 px).
