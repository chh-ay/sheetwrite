---
title: Pictures
description: "Insert, paste and drop pictures that float over the cells as Excel places them; move, resize, arrange and describe them, and keep them in XLSX files."
order: 60
icon: layers
---

A picture is an image that floats over a sheet's cells, as Excel's Insert ›
Pictures places one. It belongs to a sheet, stays where its placement says
when rows and columns change, and saves to XLSX as Excel's own picture.
Pictures need no add-on: core holds them, draws them and checks every image
that comes in.

## Add a picture

Users add pictures in three ways, each at the active cell or under the pointer:

- **Insert › Illustrations › Pictures** (KeyTip P) opens the device's file
  picker. Each chosen image goes in at the active cell. On a phone the command
  is under the Insert tab's **More**.
- **Paste** (Ctrl + V) of an image: a screenshot, an image copied in a browser
  or another application, or a picture copied in the grid. Copied cells that
  bring an image of themselves paste as cells. See
  [Pictures on the clipboard](/docs/features/grid/editing-and-clipboard/#pictures-on-the-clipboard).
- **Drop** image files on the cells. Each goes in with its top-left corner
  where it was dropped. Other files are ignored.

A new picture keeps its own size, scaled down in proportion when it is larger
than the visible cells. It is placed **Move but don't size with cells**, as
Excel places an inserted picture, named Picture 1, Picture 2 and so on, and
selected. Each picture is one undo step.

A host inserts a picture with `grid.insertPicture`, from a `Blob`, a `File`,
an `ArrayBuffer` or a `Uint8Array`:

```ts prelude="core" partial="requires a grid and a File the user picked" title="Insert a picked file at C3"
declare const file: File;
const result = await grid.insertPicture(file, {
  at: { sheet: grid.getActiveSheet(), row: 2, col: 2 },
  altText: "Quarterly sales by region",
});
if (result.status === "applied") grid.selectPicture(result.picture.id);
```

`at` defaults to the active cell, and `offsetX` and `offsetY` place the corner
inside that cell, in CSS pixels. `grid.actions.insertPictures()` opens the
file picker as the ribbon command does; call it from a click or key handler,
which the browser requires for a picker.

## What an image may be

Every image is untrusted, whether picked, pasted, dropped or read from an XLSX
file. Its format and size come from the bytes themselves, never from a file
name or a declared type:

| Check | Limit |
| --- | --- |
| Format | PNG, JPEG, GIF, WebP, BMP or SVG. A BMP is stored as the PNG it converts to, as Excel stores one. |
| Size of the file | 5 MB |
| Pixels | 16,384 on a side, 64 million in all |
| Decode | The whole image decodes before it is placed, off the main thread. A broken image is refused. |
| Pictures per sheet | 1,000 |
| Images per workbook | 1,000, and 64 MB of image data |

An image that fails a check is not inserted. The grid tells the user why, and
`insertPicture` rejects with a `SheetwriteError` whose `code` is
`invalid-picture` and whose `context.reason` is `type`, `size` or `decode`.

An SVG shows only as an image, never as part of the page, so it runs no script
and loads nothing else. Excel draws neither SVG nor WebP, so when one is
inserted the grid also draws it once as a PNG, at most 2,048 pixels on a side,
and keeps that PNG with it: Copy writes it to the clipboard, and XLSX files
carry it beside an SVG and in place of a WebP.

## Placement

Each picture has one of Excel's three placements, which Format Picture ›
Properties offers in Excel. It decides what a picture does when rows and
columns are inserted, deleted, resized or hidden:

| Placement | `anchor.kind` | What the picture does |
| --- | --- | --- |
| Move and size with cells | `"twoCell"` | Both corners stay with their cells, so rows inserted under the picture stretch it and deleting them shrinks it. |
| Move but don't size with cells | `"oneCell"` | The top-left corner stays with its cell; the size stays. The default for a new picture. |
| Don't move or size with cells | `"absolute"` | The picture stays where it is on the sheet. |

Corners are a cell and a distance into it, in CSS pixels. Change a picture's
placement, size or position with `grid.setPicture`, as one undo step:

```ts prelude="core" partial="requires a grid whose active sheet has a picture" title="Make the first picture stay put"
const [picture] = grid.getPictures();
if (picture?.anchor.kind === "oneCell") {
  grid.setPicture({
    ...picture,
    anchor: { kind: "absolute", x: 400, y: 60, width: picture.anchor.width, height: picture.anchor.height },
  });
}
```

## Select, move and resize

Pictures draw above the cells and under charts and slicers. Click or tap a
picture to select it. Drag it to move it, or drag a handle to resize it. A
corner keeps the picture's proportions while its aspect ratio is locked, as it
is for a new picture; on a picture whose aspect ratio is not locked, hold Shift
to keep them. On a touch screen each handle takes a finger 44 pixels across. On
a read-only grid you can select a picture, but not change it.

| Key | Action on the selected picture |
| --- | --- |
| Arrow keys | Move by one pixel |
| Shift + arrow keys | Move by one cell |
| Ctrl + C, Ctrl + X | Copy or cut the picture |
| Ctrl + V | Paste at the active cell |
| Delete or Backspace | Remove the picture |
| Shift + F10, or the Menu key | Open the picture's menu |
| Escape | Return to the grid |

The grid emits `picture-select` with `{ sheet, id }`, or `null`, when the
selection changes. `grid.selectPicture(id)` selects a picture and
`grid.getSelectedPicture()` reads the selection.

## The picture's menu

Right-click a picture, press Shift + F10 on it, or tap a selected picture for
its menu:

- **Cut**, **Copy** and **Paste**.
- **Bring to Front** and **Send to Back**, which move the picture over or
  under the sheet's other pictures. Each is unavailable where the picture
  already is. Hosts run them with `grid.arrangePicture(id, "front")` and
  `grid.arrangePicture(id, "back")`.
- **Edit Alt Text…**, which opens the Alt Text dialog.
- **Delete Picture**.

A read-only grid shows only the commands that change nothing.

## Alt text

A screen reader names a picture by its alt text, else by its name. **Edit Alt
Text…** opens Excel's Alt Text dialog: a description of up to 4,096
characters, and **Mark as decorative**, for a picture that only decorates. A
decorative picture keeps no description, and a screen reader announces it as
its name and "decorative". OK saves both as one undo step;
`grid.editPictureAltText(id?)` opens the dialog for a picture or the selected
one, and `setPicture` sets `altText` and `decorative` directly.

An image that cannot be drawn, such as one a browser refuses to decode, shows
"The picture can't be displayed." in its frame.

## Copy and paste

Copy and Cut write the picture's image as a PNG, which other applications
paste. A paste in the same grid places the same picture again, with its alt
text, placement and size, as a new picture. See
[Pictures on the clipboard](/docs/features/grid/editing-and-clipboard/#pictures-on-the-clipboard).

## In the document

A workbook holds each image once in `Workbook.media`, keyed by the SHA-256 of
its bytes (`sha256-` and the hexadecimal digest), and each picture in
`Sheet.pictures` names its image by that ID. The same image pasted twice is
stored once.

| Operation | What it does |
| --- | --- |
| `addMedia` | Adds an image. Adding one that is there already changes nothing, so it never conflicts. |
| `setPicture` | Adds or replaces a picture, with an optional `index` in the drawing order. |
| `removePicture` | Removes a picture. Its image stays, so undo and a collaborator's late edit can still show it. |

Undo, redo, collaboration, version history and copies of a sheet carry
pictures like any other change. A saved snapshot keeps only the images that
some picture shows.

## Pictures in XLSX files

Opening an XLSX file reads its pictures into `Sheet.pictures`, with their
placement, name, alt text, decorative mark and locked aspect ratio, and checks
every image part as an inserted image is checked. Saving writes them as
Excel's own pictures, each image once, an SVG with its PNG as Excel stores
one, and a WebP as its PNG.

A picture Sheetwrite cannot show as Excel does stays in the file as it was:
a linked, cropped, turned, flipped or grouped picture, or one whose image is
not a PNG, JPEG, GIF or SVG within the limits, such as a WebP another
application wrote. See
[Kept parts and round trips](/docs/import-export/kept-parts-and-round-trips/).

## Methods

| Method | What it does |
| --- | --- |
| `getPictures(sheet?)` | Copies of a sheet's pictures, in drawing order. |
| `insertPicture(source, options?)` | Checks and inserts an image as a picture; see [Add a picture](#add-a-picture). |
| `setPicture(picture, sheet?)` | Adds or replaces a picture, as one undo step. Its image must already be in `Workbook.media`. |
| `removePicture(id, sheet?)` | Removes a picture, as one undo step. |
| `arrangePicture(id, "front" \| "back", sheet?)` | Bring to Front or Send to Back. |
| `editPictureAltText(id?)` | Opens the Alt Text dialog. |
| `selectPicture(id, sheet?)` and `getSelectedPicture()` | Select a picture, or read the selection. |
| `actions.insertPictures()` | Opens the file picker of Insert › Pictures. |
