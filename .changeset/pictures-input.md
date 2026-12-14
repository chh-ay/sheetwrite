---
"@sheetwrite/core": minor
---

Pictures come in as in Excel: Insert › Illustrations › Pictures (KeyTip P, `grid.actions.insertPictures()`) picks image files from the device, an image on the clipboard pastes as a picture at the active cell, and image files dropped on the cells land where they drop. With a picture selected, Copy and Cut write its image as PNG, and a paste in the same grid places it again with its alt text, mode and size. A file or clipboard image that is not a PNG, JPEG, GIF, WebP, BMP or SVG within the size limits is refused with a message.
