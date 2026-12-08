---
id: fill-underline-look
issue: "#1476"
input: "none; format the cells in a new workbook"
result: "a screenshot of A1:D6 at 100 % zoom"
---

# How Excel draws underlines, diagonal borders, patterns and gradients (#1476)

Sheetwrite draws these formats from what the XLSX file says; how Excel places them on screen is not in Microsoft's documentation. In a new workbook, at 100 % zoom, make columns A to D 20 characters wide and rows 1 to 6 30 points tall, then use Format Cells:

1. **Font › Underline**, on the text `Ab` in A1 to A4: Single, Double, Single Accounting, Double Accounting. In A5 type `1234.5` with Double Accounting. Sheetwrite draws Single and Double under the text only, Double's second line 2 px below the first, and the accounting underlines about 0.6 em below the text's middle (0.4 em for Single), across the cell between its 6 px paddings for text, and under the digits only for a number.
2. **Border › the two diagonal buttons**, in B1 (down), B2 (up) and B3 (both, red, thin). Sheetwrite draws each from corner to corner.
3. **Fill › Pattern Style**, in C1 to C6: 75 % Gray, 25 % Gray, Vertical Stripe in red over yellow, Reverse Diagonal Stripe, Thin Horizontal Crosshatch, 12.5 % Gray, all with Automatic pattern color except C3. Sheetwrite repeats an 8 × 8 pixel tile per pattern from the window's top-left corner and draws Automatic as the text color.
4. **Fill › Fill Effects**, two colors white and blue, in D1 to D5: Horizontal, Vertical, Diagonal up, From center, From corner. Sheetwrite runs a linear gradient corner to corner at 45° whatever the cell's shape, and a path gradient as rectangles growing from the first color out to the cell's edges.
5. **Fill Effects' defaults and variants**: open Fill Effects on an empty cell and note Color 1 and Color 2 (Sheetwrite starts from white and Blue, Accent 1). Then pick each shading style's variants in E1 to E20 and save. Sheetwrite makes, for Horizontal, Vertical, Diagonal up and Diagonal down, `degree` 90, 0, 45 and 135 with Color 1 first (variant 1), the opposite angle (variant 2), and three bands with Color 2 (variant 3) or Color 1 (variant 4) in the middle; for From corner, the path from the top-left, top-right, bottom-left and bottom-right corners; and for From center, Color 1 (variant 1) or Color 2 (variant 2) in the middle.

Record, for each step, what differs from Sheetwrite's drawing: the underline offsets and lengths (step 1, and whether A5's accounting underline spans the cell or only the number), the tile bits (step 3), the gradient's direction and shape (step 4), and the `<gradientFill>` Excel saved for each variant (step 5).
