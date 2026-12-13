---
id: showcase-download-formatting
issue: "none"
input: "**Download .xlsx** on the Formatting showcase"
result: "none; record what Excel shows"
---

# The Formatting showcase download

The [Formatting showcase](https://www.sheetwrite.dev/showcases/formatting/) has a **Download .xlsx** button. It exports the page's live workbook, with the reader's edits, through `toXlsxWorkbook`, and the sentence under it says what Excel shows; this check confirms that sentence. Use the live site after the docs deploy that ships the button, or a local docs build (`bun run --cwd docs build`, then `bun scripts/serve-docs.ts`). Press **Download .xlsx** only after the steps below name it, so the file holds those edits. The checks workbook has no sheet for this check.

1. On the Formatting showcase, press **Bold, fill and outline B3:C3**, pick **Currency** for the number format and **Georgia** for the font. Press **Download .xlsx**.
2. Open `sheetwrite-formatting.xlsx`. Write down whether Excel shows a repair message.
3. On sheet `Q1 operating budget`, write down the font, fill, borders and number format of B3:C3, A1 and G3:G15.
4. Open **Home › Conditional Formatting › Manage Rules** for D3:D9.

Expected:

- Excel opens the file without a repair message.
- B3:C3 are bold Georgia on a green fill, with a solid top and bottom border, a dashed left border and a dotted right border, and show `$84,250.00` and `$89,500.00`.
- A1 is bold Georgia. G3 shows `84250.125` (General) and G5 `$84,250.13`.
- The cell that names `Northstar Unavailable Font` keeps that font name; Excel draws it in a fallback font.
- Manage Rules lists one rule, **Cell Value < 0**, with a bold dark red font on a light red fill. D4 and the other negative variances show it.
