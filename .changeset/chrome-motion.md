---
"@sheetwrite/core": patch
---

Menus, dialogs, panes, notices and the Find and Replace bar now move as they open and close. A menu grows out of the button or cell it opened from and shrinks back into it, a dialog grows from the control that opened it, a pane slides in from its edge, and a notice rises into place. Only opacity, position and scale change, for 100 ms; each surface takes clicks and keys from its first frame, and a closing one lets the next action through at once. With reduced motion turned on in the system settings, everything opens and closes without moving. The existing `--sheetwrite-duration-*` and `--sheetwrite-ease-*` tokens set the timing.
