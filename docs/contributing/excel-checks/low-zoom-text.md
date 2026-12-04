---
id: low-zoom-text
issue: "#1476"
input: "none; type the values into a new workbook"
result: "low-zoom-text.xlsx, with a screenshot of the sheet at 10 %"
---

# Cell text at 10 % zoom (#1476)

Microsoft's zoom pages give the range (10 % to 400 %) but not what Excel draws when the text is too small to read. At 10 %, the default 11 pt font is about 1.5 px tall. Sheetwrite draws every cell's text at every zoom, as small as it comes out, so a zoomed-out sheet still shows where its data is. Sheetwrite skips no text by size.

1. In a new workbook with the default font, type `Item 1` in A1 and fill A1:A200 down. Type `12345.67` in B1 and fill B1:B200 down. Leave column C empty and type `Item 1` in D1:D200 with font size 4.
2. Set **View › Zoom** to 10 % and take a screenshot at 100 % display scaling. Save the workbook as `low-zoom-text.xlsx`.
3. Expected: columns A, B and D show marks where the text is: grey specks or short dark dashes, not readable glyphs. Column C stays blank. Rows and columns keep their gridlines.
4. Record whether column A, B or D shows no marks at all. If any of them is blank, record the smallest font size that still shows marks at 10 %, so Sheetwrite can skip text below it.

Attach the screenshot and the workbook.
