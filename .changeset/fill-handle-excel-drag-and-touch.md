---
"@sheetwrite/core": patch
---

While the fill handle drags, the cells keep showing their own values, as in Excel: the dashed outline shows the cells the fill will cover and the tip shows the value the last one will get. Before, each new cell's value was drawn faintly over the value already in it, so neither could be read. On a touch screen the fill handle is a round grip twice the size, a finger within 22 px of it grabs it, and dragging it fills instead of panning the sheet; before, the browser took the drag as a pan and cancelled the fill. A tap near the grip that drags no fill selects the tapped cell.
