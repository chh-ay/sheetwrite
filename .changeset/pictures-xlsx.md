---
"@sheetwrite/core": minor
"@sheetwrite/xlsx": minor
---

Pictures open from and save to XLSX as Excel's own pictures. Import reads each picture with its placement (Move and size with cells, Move but don't size with cells, or Don't move or size with cells), name, alt text, decorative mark and locked aspect ratio, and checks every image part as untrusted: its format and size come from its own header, and anything other than a PNG, JPEG, GIF, WebP or SVG within the picture limits stays a kept part. A linked, cropped, turned or grouped picture stays a kept part too. Export writes each image once under `xl/media`, and an SVG with the PNG rendition Excel shows where it has no SVG; an inserted SVG now keeps that rendition in `WorkbookMedia.fallback`.
