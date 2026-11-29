---
"@sheetwrite/core": patch
---

Format Cells' Alignment, Font, Border and Fill tabs no longer spread their settings down the dialog: every tab keeps its rows at the top. The four tabs now follow Excel's layout. Alignment groups its settings under Text alignment and Text control. Font has Excel's Font, Font style and Size lists, an Underline box, a Color button that opens the palette (with Automatic in it), Effects and a Preview. Border has the None, Outline and Inside presets, a line button for each edge and for the lines between cells around a preview, and a line Style and Color. Fill shows the theme and standard colours, No Color, More Colors… and a Sample. Choosing a category, font, style or colour now previews on the selected cells at once. The command icon sheet gains three glyphs: `borderInside`, `borderInsideHorizontal` and `borderInsideVertical`.
