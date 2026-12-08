---
"@sheetwrite/xlsx": patch
---

Charts whose categories have levels now open in Excel with every level of labels:
- The category axis writes `c:noMultiLvlLbl val="0"`, as Excel does. Without it, Excel draws one row of labels.
- A dashboard chart over a pivot that no pivot item writes now gets its points written as cells under the chart, laid out as a tabular pivot writes them, and its categories read those cells. Before, the categories were a `#REF!` reference, and Excel dropped their cached labels.
