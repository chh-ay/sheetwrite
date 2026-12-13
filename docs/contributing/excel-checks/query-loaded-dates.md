---
id: query-loaded-dates
issue: "#1502"
input: "none; type the values into a new workbook"
result: "none; record what Excel shows"
---

# The number format of a date a query loads (#1502)

Sheetwrite loads a date column of a saved query in the short date of the locale, `m/d/yyyy` in en-US, as it reads Excel's behaviour. Confirm it with a date column Power Query types as Date.

1. In a new workbook, type `Day` in A1 and `2024-01-02` in A2, and save the sheet as `days.csv`.
2. In a new workbook, select **Data › From Text/CSV**, choose `days.csv`, check that Power Query types `Day` as Date, and select **Load**.
3. Select the loaded `1/2/2024` cell and open **Format Cells › Number**.

Expected (Sheetwrite's answer):

- The cell shows `1/2/2024`, right-aligned.
- Format Cells shows the Date category with the system short date, `*3/14/2012`, whose code is `m/d/yyyy`.

Record what differs.
