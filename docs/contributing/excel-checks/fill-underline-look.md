---
id: fill-underline-look
issue: "#1476"
input: "none; format the cells in a new workbook"
result: "a screenshot of A1:D6 at 100 % zoom"
---

# How Excel draws underlines, diagonal borders, patterns and gradients (#1476)

Sheetwrite draws these formats from what the XLSX file says; how Excel places them on screen is not in Microsoft's documentation. In a new workbook, at 100 % zoom, make columns A to D 20 characters wide and rows 1 to 6 30 points tall, then use Format Cells:

1. **Font › Underline**, on the text `Ab` in A1 to A4: Single, Double, Single Accounting, Double Accounting. In A5 type `1234.5` with Double Accounting. Sheetwrite draws Single and Double under the text only, Double's second line 2 px below the first, and the accounting underlines about 0.6 em below the text's middle (0.4 em for Single), across the cell between its 6 px paddings, for text and numbers alike.
2. **Border › the two diagonal buttons**, in B1 (down), B2 (up) and B3 (both, red, thin). Sheetwrite draws each from corner to corner.
3. **Fill › Pattern Style**, in C1 to C6: 75 % Gray, 25 % Gray, Vertical Stripe in red over yellow, Reverse Diagonal Stripe, Thin Horizontal Crosshatch, 12.5 % Gray, all with Automatic pattern color except C3. Sheetwrite repeats an 8 × 8 pixel tile per pattern from the window's top-left corner and draws Automatic as the text color.
4. **Fill › Fill Effects**, two colors white and blue, in D1 to D5: Horizontal, Vertical, Diagonal up, From center, From corner. Sheetwrite runs a linear gradient corner to corner at 45° whatever the cell's shape, and a path gradient as rectangles growing from the first color out to the cell's edges.

Record, for each step, what differs from Sheetwrite's drawing: the underline offsets and lengths (step 1, and whether A5's accounting underline spans the cell or only the number), the tile bits (step 3) and the gradient's direction and shape (step 4).
