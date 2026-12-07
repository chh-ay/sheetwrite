---
"@sheetwrite/core": patch
---

On a touch screen, dialog buttons are lighter: a 36 px box with a radius to match and balanced side padding, flat (a tint, no outline) unless primary, danger, pressed or checked, while a transparent area around the box keeps the whole 44 px target. A button in a row of fields keeps its own width instead of growing to a field's share.

On a phone, the Rules Manager's and the Sort dialog's actions sit in a grid of equal cells instead of wrapping into ragged rows, the fields in their list rows (a rule's Applies to, a sort level's lists) read as text until tapped, and the Rules Manager's header keeps to one line. Desktop dialogs do not change.
