---
"@sheetwrite/core": patch
---

Highlight Cells Rules › Greater Than, Less Than, Between and Equal To now open with a value already filled in from the selection, so the rule shows on the cells at once:
- Greater Than and Less Than: the midpoint of the selection's lowest and highest numbers;
- Between: the points a quarter and three quarters of the way between them;
- Equal To: the active cell's value.

The `highlight-rule-defaults` Excel check compares these values with Excel's.

Slicer › Buttons › Width shows the width the buttons are drawn at while it is automatic, as Excel's does. It stays automatic until a width is typed.

PivotTable Analyze has Excel's Filter group:
- Insert Slicer and Insert Timeline open the same lists as Insert › Filters;
- Filter Connections lists the slicers and timelines of the PivotTable's data source and connects or disconnects them, in one undo step.
