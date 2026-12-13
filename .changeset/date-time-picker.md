---
"@sheetwrite/core": minor
"@sheetwrite/react": minor
"@sheetwrite/vue": minor
"@sheetwrite/svelte": minor
---

A cell formatted as a date, a date and time or a time gets a picker under its editor. It opens on F2, a double-click or a tap. Typing in a cell keeps it closed until Alt+Down, and typed entry works as before. Alt+Down moves into the calendar: the arrow keys move a day or a week, Page Up and Page Down a month (with Shift, a year), Home and End go to the week's ends, Enter commits and Escape cancels. A format with a time adds hour, minute and, when the format shows them, second fields, plus AM/PM for a 12-hour format. The picker writes the text Excel's formula bar shows, so the entry passes the same checks as typed text. It reads Excel's 1900 date serials, the fictional 29 February 1900 included. Month and weekday names and the first day of the week follow the column's `numberLocale`. On a touch screen the days are 44 px targets and the keyboard stays down until Type. Where the grid is too small for the popover, the picker opens as a bottom sheet across the screen. The new `datePicker` grid option, which the React, Vue and Svelte grids also take, turns the picker off (`false`) or replaces it with a `CellEditor`.

The cell editor grows over the cells beside it while its text is wider than its cell, as Excel's does: to the left for right-aligned text and both ways for centred text, up to the grid's edge. Text in a cell at the right edge of a phone's screen shows whole.
