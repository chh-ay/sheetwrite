---
"@sheetwrite/core": minor
---

Pictures float over a worksheet, as Excel's Insert › Pictures places them.

`grid.insertPicture(source, { at, altText, name })` takes a PNG, JPEG, GIF, WebP, BMP or SVG image as a `Blob`, `ArrayBuffer` or `Uint8Array`:

- **Checks.** The image is at most 5 MB and 16,384 pixels on a side. Its format is read from its own bytes, never from a file name or MIME type, and it is decoded off the main thread before it is accepted. A bitmap is stored as PNG. Anything else rejects with a `SheetwriteError` whose code is `invalid-picture`.
- **Placement.** The picture lands at the active cell at the image's own size, scaled down to fit the visible cells. It moves with its cell but keeps its size, Excel's default for a picture.

The document holds each image once, in `Workbook.media`, and each picture in `Sheet.pictures`. A picture's anchor is one of Excel's three modes:

- `twoCell`: move and size with cells;
- `oneCell`: move but don't size;
- `absolute`: don't move or size.

Row and column inserts, deletes and moves follow the picture's mode. Undo puts back the exact corners a deletion collapsed.

The new `addMedia`, `setPicture` and `removePicture` operations carry pictures through undo, sync, persistence and version history. Snapshots validate every image against its bytes.

A selected picture moves by drag or arrow keys and resizes from its handles. A corner handle keeps its proportions, as Lock aspect ratio does. Delete removes it.

Screen readers name a picture by its alt text. `getPictures`, `setPicture`, `removePicture`, `selectPicture`, `getSelectedPicture` and the `picture-select` event complete the API.

On a touch screen, the resize handles of pictures, charts and slicers take a 44 px hit area around their small squares.
