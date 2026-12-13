---
id: text-date-codes
issue: "#1525"
input: "none; type the formulas into a new workbook"
result: "none; record what Excel shows"
---

# TEXT with date and time codes that Microsoft's pages leave open

`TEXT` reads every date and time code of [Format numbers as dates or times](https://support.microsoft.com/en-us/office/format-numbers-as-dates-or-times-418bd3fe-0577-47c8-8caa-b4d30c528309). The page does not say how these codes show, so Sheetwrite's answers below are its reading, not Excel's.

1. In a new workbook, type each formula into column A, from A1 down.
2. Record what each cell shows.

| Formula | Sheetwrite |
|---|---|
| `=TEXT(0.75,"h:mm am/pm")` | `6:00 PM` (capitals however the code is written, as Excel 16.0.20625 shows) |
| `=TEXT(0.75,"h:mm a/p")` | `6:00 p` |
| `=TEXT(40944,"y")` | `12` |
| `=TEXT(40944,"yyy")` | `2012` |
| `=TEXT(40944,"mmmmmm")` | `February` |
| `=TEXT(40944,"ddddd")` | `Sunday` |
| `=TEXT(0.999999,"hh:mm:ss")` | `00:00:00` (rounded to the next day) |
| `=TEXT(0.999999,"d hh:mm:ss")` | `1 00:00:00` |
