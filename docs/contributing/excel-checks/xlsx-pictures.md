---
id: xlsx-pictures
issue: "#1916"
input: "`inputs/xlsx-pictures-sheetwrite.xlsx`"
result: "`xlsx-pictures-excel.xlsx`"
---

# Pictures in an exported workbook (#1916)

Microsoft documents a picture's three placements ([Move or resize a picture, shape, text box, or WordArt](https://support.microsoft.com/en-us/office/move-or-resize-a-picture-shape-text-box-or-wordart-8a36e2c4-a6cd-47ac-a0f8-0e3a01ef2c2e)), alt text and Mark as decorative ([Everything you need to know to write effective alt text](https://support.microsoft.com/en-us/office/everything-you-need-to-know-to-write-effective-alt-text-df98f884-ca3d-456c-807b-1a1fa82f5dc2)), and that Excel keeps a PNG beside each SVG it inserts ([Insert SVG images in Microsoft Office](https://support.microsoft.com/en-us/office/insert-svg-images-in-microsoft-office-69f29d39-194a-4072-8c35-dbe5e7ea528c)). These steps check that Excel reads them from Sheetwrite's export as Excel writes them itself.

Sheet `Pictures` holds four pictures:

- `Green`, a 96 by 48 PNG over B2:D5, placed **Move and size with cells**, with the alt text "A green band," and, on a second line, "which moves and sizes with cells B2:D5".
- `Orange`, a 24 by 16 JPEG at B8, 8 pixels right and 4 down, shown 72 by 48 pixels, placed **Move but don't size with cells**, marked as decorative, its aspect ratio not locked.
- `Blue`, a 32 by 32 SVG with a 64 by 64 PNG beside it, 384 pixels from the left and 40 from the top, shown 64 by 64, placed **Don't move or size with cells**, with the alt text "A blue square".
- `Purple`, a 20 by 20 WebP at B12, shown 40 by 40, placed **Move but don't size with cells**, with the alt text "A purple square". Excel draws no WebP, so Sheetwrite writes it as its PNG.

1. Open the file. Write down whether Excel shows a repair message, and whether each picture shows: a green band, an orange box, a blue square and a purple square.
2. For each picture, right-click it and open **Size and Properties** (**Format Picture › Size & Properties**). Write down its Height and Width, whether **Lock aspect ratio** is checked, and its **Properties** placement.
3. For each picture, right-click it and choose **Edit Alt Text…**. Write down the text, with its line break, and whether **Mark as decorative** is checked.
4. Select the Blue picture. Write down whether **Graphics Format** shows on the ribbon, which Excel shows for an SVG.
5. Insert two rows above row 3 and widen column C. Write down which pictures moved and which changed size.
6. Undo step 5 and save as `xlsx-pictures-excel.xlsx`.

Expected:

- Excel opens the file without a repair message and shows the four pictures, Purple as a purple square.
- Green is placed Move and size with cells, Orange Move but don't size with cells, Blue Don't move or size with cells. Lock aspect ratio is checked for Green and Blue and cleared for Orange.
- Green's alt text is the two lines; Orange is marked as decorative; Blue's alt text is "A blue square".
- Blue is an SVG: Graphics Format shows for it.
- After step 5, Green did not move, as its top row is above the inserted rows, and grew taller and wider; Orange and Purple moved down and kept their sizes; Blue did not move or change.
- After import, Sheetwrite has the four pictures with the same placements, sizes, alt text and decorative mark, Blue's image is the SVG with its PNG, and Purple's is the PNG.
