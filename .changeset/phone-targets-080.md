---
"@sheetwrite/core": patch
---

The last controls under a touch target from the 0.8.0 sweep reach 44 px on a touch screen:
- a check, radio or switch with no label around it, such as the Rules Manager's Stop If True;
- a timeline's Time Level, which WebKit drew 18 px tall. It now draws as accent text with a chevron in every browser, as Excel's does;
- a selected chart's Chart Elements button;
- New Formatting Rule's colour boxes, now as tall as the lists beside them;
- a filter dialog's OK.
