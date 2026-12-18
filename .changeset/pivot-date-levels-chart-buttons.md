---
"@sheetwrite/core": patch
---

PivotTable Fields lists each level of a grouped date field as its own field, as Excel does: a date grouped by days and months shows `Days (OrderDate)` and `Months (OrderDate)` beside `OrderDate`, and each can be ticked, dragged, moved with its menu or removed on its own, Report Filter included. Grouping a date field, from the Grouping dialog or the new Group… entry of a date field's menu in the field list, names the levels as Excel does and keeps the date field itself in the list.

A selected chart's buttons (Chart Elements, and Edit chart on touch screens) sit just outside the chart's right edge, as in Excel, or outside another edge when the sheet shows no room there. They no longer cover a PivotChart's field buttons, legend or title. When a chart leaves no room around it, they sit in its top row beside the field buttons, or under that row on a narrow screen. A PivotChart's field buttons stay on the part of the chart the sheet shows, so a chart that runs past the edge of the screen keeps them whole.

Dragging a chart, slicer or picture onto the blank columns past a sheet's last column moves it there instead of leaving it where it was.
