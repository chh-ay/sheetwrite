---
"@sheetwrite/core": patch
---

Insert › Chart splits the selection as Excel does. Leading columns of dates or text give the categories (one level each), and each numeric column is a series named by its header, so a Date column no longer becomes Series 1. A blank top-left cell makes the first row and column labels, and with as many or more columns than rows of values each row is a series. The Chart panel shows the same split.
