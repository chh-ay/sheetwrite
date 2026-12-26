---
title: Editing and clipboard
description: Edit cells inline, copy and paste with other spreadsheet apps, and undo or redo changes.
order: 50
icon: copy
glyph: paste
---

Users edit cells in place, copy and paste with Excel and Google Sheets, and undo or redo each change.

```ts prelude="core" partial="requires the grid from Full setup" title="Edit A1, then undo and redo"
grid.on("edit-commit", (e) => console.log("committed", e));
grid.beginEdit(0, 0, "42"); // open the editor on A1 with the text "42"
// The user presses Enter: A1 becomes 42 and the selection moves to A2.
// Later, after the commit:
grid.undo(); // A1 is 10 again
grid.redo(); // A1 is 42 again
```

<div class="sw-grid-result" data-selected="A2" data-caption="Result: after Enter commits the edit (or after redo), A1 is 42 and A2 is selected. This is a static illustration, not an editor.">

| 42 | 30 |
| --- | --- |
| 20 | 40 |

</div>

<details>
<summary>Full setup</summary>

```ts compile title="Edit a cell, then undo the edit"
import { createGrid, type ColumnarData, type Workbook } from "@sheetwrite/core";
import "@sheetwrite/core/styles.css";

const host = document.querySelector<HTMLElement>("#grid");
if (host === null) throw new Error("Missing #grid host");
host.style.height = "320px";

const workbook: Workbook = {
  activeSheet: "sheet1",
  sheets: [{
    id: "sheet1",
    name: "Sheet1",
    rowCount: 2,
    columns: [
      { key: "a", header: "A", width: 120 },
      { key: "b", header: "B", width: 120 },
    ],
  }],
};
const data: ColumnarData = {
  rowCount: 2,
  columns: { a: new Float64Array([10, 20]), b: new Float64Array([30, 40]) },
};

const grid = await createGrid(host, { workbook, data });
grid.on("edit-commit", (e) => console.log("committed", e));
grid.beginEdit(0, 0, "42");
// The user presses Enter: the grid commits A1 and moves down.
// Run these later, after the user commits:
// grid.undo(); // A1 has its old value again
// grid.redo(); // A1 has the committed edit again
```

</details>

`beginEdit(row, col, initial?, selectAll?)` opens the editor at a view cell. Enter commits the edit and emits `edit-commit`. `undo()` and `redo()` step through the history.

[Try it live → Spreadsheet showcase](/showcases/spreadsheet/)

## Inline editing

Editing happens in a single real `<textarea>` on top of the active cell. The grid never recycles it across cells, so **IME composition and focus survive scrolling**. Composing CJK text or other input methods is safe. Begin editing by double-clicking, pressing F2, or just typing. F2 and double-click put the caret at the end of the text; Backspace clears the active cell and opens it.

The editor keeps the cell's look, as Excel's in-cell editor does: its font (family, size, bold, italic), color, underline or strikethrough, and its horizontal alignment, so right-aligned or centered text stays where it is while you edit. Without an alignment of its own, the cell follows Excel's General rule for the text being edited: a value opened with F2 or a double-click sits where it is shown (numbers and every value of a number or currency column at the right, TRUE and FALSE centered, text at the left), while a formula and a newly typed entry start at the left unless the column is a number or currency column. A [custom editor](/docs/features/grid/custom-editors/) keeps its own look.

As in Excel, typing opens the editor in **Enter mode** and F2 or double-click opens it in **Edit mode**. F2 switches between the two.

The editor and the formula bar open a date, a time or a percentage as Excel's formula bar shows it, in any column but a `text` one: a `date` column, and a cell of a `general`, `number` or `currency` column in a date, time or percent format. A percentage shows as `15%`. A time uses the clock of the column's `numberLocale`, whatever the cell's format: `9:30:00 PM` in `en-US` (the default) and `21:30:00` in `de-DE` or `en-GB`. A date uses the short date of the same locale, with a four-digit year: `1/15/2026` in `en-US`, `15.01.2026` in `de-DE` and `15/01/2026` in `en-GB`, and a date with a time shows both, two spaces apart (`1/15/2026  9:30:00 AM`), as Excel's formula bar does. In `de-DE` Excel shows a whole date with its time too (`15.01.2026  00:00:00`), and so does Sheetwrite. A date Excel cannot show (before 1900 or past 9999), which fills its cell with `#`, opens as its stored number. Typing that text back reads the same value.

In a cell with a percent format, the first digit you type brings the `%`, as in Excel: `7` is 7% and `0.5` is 0.5%. A pasted `7` is 700%, and so is one typed after F2 or in the formula bar; a number that starts with its point, such as `.5`, is 50%. On a touch screen, an empty cell opened with a double-tap gets the sign, too.

The [status bar](/docs/features/grid/status-bar/) names the mode, as Excel's does: **Ready** with no edit open, **Enter**, **Edit**, and **Point** while an arrow key or a click has just picked a reference for a formula. Typing ends Point mode. Your code reads the mode with `grid.getCellMode()` (`"ready"`, `"enter"`, `"edit"` or `"point"`) and hears changes with the `cell-mode` event. A [custom editor](/docs/features/grid/custom-editors/) counts as Edit mode, and a list rule's list as Ready.

Commit and navigation keys:

| Key | Result |
| --- | --- |
| Enter / Shift + Enter | Commit, move **down** / **up**. Inside a selected range the active cell moves within the range. After a run of Tab entries, Enter goes to the next row in the column where the run started, so you can type a table row by row. Accepts an [AutoComplete](#autocomplete) completion. |
| Tab / Shift + Tab | Commit, move **right** / **left**, within a selected range. Accepts an AutoComplete completion. |
| Ctrl/Cmd + Enter | Commit and stay. With a range selected, write the entry into every selected cell; relative references shift. |
| Alt + Enter | Insert a line break. |
| Arrow keys | Enter mode: commit and move, or in a formula after an operator, point at a cell (Shift extends the reference). Edit mode: move the caret. |
| F4 | Cycle the reference at the caret through `A1`, `$A$1`, `A$1` and `$A1`. |
| Backspace / Delete | Delete a character, or the text AutoComplete added. |
| Escape | Cancel the edit. |
| Blur (click away) | Commit in place. A formula with a problem stays open (see below). |

While the IME is composing, keystrokes belong to the composition. The grid does not treat them as navigation. Editing emits `edit-begin` and `edit-commit` events.

### A formula with a problem

As in Excel, each of these keys checks a formula before it stores it ([How to avoid broken formulas](https://support.microsoft.com/en-us/excel/how-to-avoid-broken-formulas-in-excel)):

- When only closing parentheses are missing at the end, they are added: `=SUM(A1:A3` stores `=SUM(A1:A3)`.
- Any other syntax error stores nothing. A message says "There's a problem with this formula." and names the problem, for example "This ) has no matching (.". After OK the edit stays open with the problem selected, so you can fix it; Escape cancels the edit as usual. Enter in the formula bar does the same, and the bar keeps the focus.
- A call of a known function with the wrong number of arguments (`=PI(1)`, `=AND()`, `=SUM()`), with an incomplete pair (`=COUNTIFS(A1:A9)`), or with a value where an argument must be a reference (`=COUNTIF(1/0,">1")`, `=ROW(1)`, `=OFFSET(1,0,0)`, `=SUMIF(A1:A3,1,{1,2,3})`) is refused the same way, with "PI takes at most 0 arguments." or "COUNTIF needs a reference here, such as A1:A10, not a value.". The engine refuses these formulas too, as it refuses a syntax error: a formula that an API call or a snapshot holds is kept and its cell shows `#VALUE!`; an XLSX import drops it and keeps the value the file saved, and an XLSX export writes the cell's value instead, each with a `formula-loss` warning, as Excel removes such a formula from a workbook it opens. The argument counts and reference arguments come from the formula contract inventory, which typed entry and the engine both read.

An unknown function name is not a syntax error: `=SUMM(A1:A3)` is stored and the cell shows `#NAME?`, as in Excel.

### Typing an error value

As in Excel, typing one of the error constants, `#NULL!`, `#DIV/0!`, `#VALUE!`, `#REF!`, `#NAME?`, `#NUM!`, `#N/A`, `#SPILL!`, `#CALC!` or `#GETTING_DATA`, in any letter case, stores that error value, not text: `=ISNA(A1)` is `TRUE` for a typed `#N/A`, and `=SUM(A1:A3)` returns it. A leading apostrophe (`'#N/A`) or the Text format (`@`) keeps it as text. A formula cannot contain `#SPILL!` or `#CALC!`: Excel refuses `=#SPILL!` as it is entered, and so does the grid. Copy and paste, Paste Values, the fill handle and Ctrl+D keep a typed error an error, and pasting `#N/A` from another app reads it as typed.

### AutoComplete

As in Excel, typing a text entry completes it from the entries in the same column ([Turn automatic completion of cell entries on or off](https://support.microsoft.com/en-us/excel/turn-automatic-completion-of-cell-entries-on-or-off)). The grid reads the distinct text values of the filled cells directly above and below the edited cell, up to the first empty cell each way and at most 100,000 rows each way. The engine reads them once per edit, on the first typed character. When exactly one of them begins with what you typed, ignoring letter case, the editor shows the rest of it selected:

- Enter, Tab, Ctrl/Cmd + Enter, an arrow key in Enter mode or clicking away stores the completed entry, in the entry's own letter case.
- Backspace or Delete removes the added text; typing on replaces it and completes again.
- Nothing is completed when you type a formula, a number, a date or a logical value, or when no entry or more than one entry begins with the typed text. Numbers, dates and logical values in the column are never entries.
- During IME composition nothing is completed; the composed text is completed when the composition ends. Formula help, the function list after `=`, is separate: AutoComplete never acts on a formula.
- The code loads with the first edit, so the grid's first load does not carry it; the edit a key opened is completed as soon as it arrives.

Excel turns AutoComplete off with **Enable AutoComplete for cell values**. In Sheetwrite, set `config: { autoComplete: false }`; `setConfig` turns it on or off for the next edit.

#### The list of matching entries

Excel completes nothing while two or more entries begin the typed text: with `North` and `Northeast` in the column, `Nor` shows nothing until you type `Northe`. Sheetwrite then lists those entries under the editor, sorted A to Z, so you see the spellings the column already uses and can pick one. The list is extra and takes no key until you ask: Enter, Tab, Escape and the arrow keys do what Excel does. **Alt+Down** moves into the list; then the arrow keys, Page Up, Page Down, Home and End move in it, Enter or Tab puts the entry in the cell and commits as usual, Escape returns to the editor, and any other key types on. A click on an entry puts it in the cell. The list shows up to 50 entries; with more, it waits until typing narrows them. It reads nothing more than AutoComplete does, and `config: { autoComplete: false }` turns it off too.

### Pick From Drop-down List

As in Excel, **Alt+Down** on a cell, or **Pick From Drop-down List…** in its context menu, opens a list under the cell with AutoComplete's entries: the distinct text entries above and below it in the column, one per spelling that differs in more than letter case, sorted A to Z ([Keyboard shortcuts in Excel](https://support.microsoft.com/en-us/office/keyboard-shortcuts-in-excel-1798d9d5-842a-42b8-9c99-9b7213f0040f)). Arrow keys, Page Up, Page Down, Home and End move in the list and typing jumps to the first entry that begins with the typed letters. Enter or a click puts the entry in the cell, which stays active; Escape or a click away closes the list. A column without text entries opens nothing. On an AutoFilter header Alt+Down opens the filter dropdown, and on a cell with a list rule the rule's list. `grid.actions.pickFromList()` opens it on the focus cell. The list works whether or not AutoComplete is on, as in Excel.

### Date and time picker

Excel's desktop app has no date picker: you type a date, and typing still works exactly that way here. A cell whose number format shows a date or a time also gets a picker under the editor. It opens on **F2**, a double-click or a tap. When you start typing in a cell it stays closed, so fast entry down a column sees no popup, until you press **Alt+Down**. The picker writes the text Excel's formula bar shows for the day you pick (`11/23/2026 9:00:00 AM`), so Enter, Tab and a click away commit it as typed text, with the same checks. Typing in the editor moves the picked day as you type.

- **Keyboard.** **Alt+Down** moves into the calendar. The arrow keys move a day or a week, **Page Up** and **Page Down** move a month (with **Shift**, a year) and **Home** and **End** go to the ends of the week. **Enter** commits, **Escape** cancels the edit and **Alt+Up** returns to the text. **Tab** goes round the picker's controls. The month title switches to a grid of the year's months.
- **Formats.** A date with a time (`yyyy-mm-dd hh:mm`) adds hour and minute fields, and a seconds field when the format shows seconds. An `AM/PM` format adds the AM/PM choice; a 24-hour format shows none. A format that shows only a time has only the time row, with **Now**. Picking a day keeps the cell's time, and setting the time keeps its day. Month and weekday names and the first day of the week follow the column's `numberLocale`.
- **Dates.** The picker reads and writes Excel's 1900 date serials, including Excel's fictional 29 February 1900 (serial 60). A workbook saved with the 1904 date system is moved to 1900 serials when it loads, so its dates pick the same way.
- **Touch.** On a touch screen the days, arrows and time fields are 44 px targets and the keyboard stays down; **Type** brings it up for typed entry.

`datePicker: { weekNumbers: "iso" }` shows the number of each week before its days; without it there are none. There are two ways to count:

- `"iso"` follows ISO 8601: weeks start on Monday, whatever the locale, and week 1 is the week with the year's first Thursday. A year has 52 or 53 weeks.
- `"locale"` follows the column's locale: weeks start on its first day, and week 1 is the first one with four days in the new year, as in most of Europe, or the one with January 1, as in the United States.

Any other text throws a `SheetwriteError` with code `invalid-argument` when the grid is created.

A week can count for the neighboring year: by ISO, January 1, 2027 is in week 53 of 2026. The numbers are labels. They can't be chosen, and the arrow keys and the date written to the cell stay the same.

`datePicker: false` turns the picker off. A [custom editor](/docs/features/grid/custom-editors/) passed as `datePicker` edits date and time cells in its place. A column's own `editor`, a formula and a list or checkbox rule keep their own edit.

An editor whose text is wider than its cell grows over the cells beside it, as Excel's does: to the left for right-aligned text, both ways for centred text. It stops at the grid's edge, so text near the right edge stays in view.

### Event order

`beginEdit` closes the previous editor. It selects the requested cell, or keeps the selection when the cell is inside it and makes the cell active. It emits `selection` when that changes the selection, then emits `edit-begin` before it opens the editor. A synchronous handler can replace or cancel the request without the old editor reopening.

Successful completion emits `change`, then `edit-commit`, then the navigation's `selection` event. Rejected completion does not emit `edit-commit` or navigate. Event addresses remain view coordinates: under a filter, hidden rows or a view sort, `addr` counts the rows the view shows. Each event also carries the cell in sheet rows, `sheetAddress` on `edit-begin` and `edit-commit` and `sheetFocus` on `selection`; use the sheet address to store or look up data.

### Formula bar

During an edit the cell editor and the formula bar ([`createFormulaBar`](/docs/api/core-shell/create-formula-bar/)) share one draft, as in Excel. Every keystroke, paste, IME step, undo or picked reference in the cell editor shows in the bar, and typing in the bar shows in the cell, which opens its editor without taking focus. Escape in either cancels the edit and both show the stored value again; Enter in either commits and moves on. Moving focus between the two keeps the edit open.

The buttons before the text are Excel's:

- **Cancel** drops the edit, as Escape does. **Enter** stores it and keeps the cell selected; when several cells are selected, the next one becomes the active cell. Both follow an edit in the cell or in the bar, and are grey while nothing is edited. On a phone, which has no Escape key, they take the name box's place during an edit.
- **Insert Function** (_fx_), or **Shift+F3**, asks for a function and then for its arguments, in the two steps below. On a cell with a formula, or with the caret in a call, it goes straight to that call's arguments. It is grey while you type text that is not a formula.

The arrow after the text, or **Ctrl+Shift+U** in the grid or the bar, expands the bar to several lines, so a long formula wraps and shows whole; the same again makes it one line. On a phone the arrow shows only while the text does not fit.

#### Insert Function

The first step finds the function. Type a name, or words for what it should do, such as `rounds a number`; or pick a category. The dialog shows the call and one sentence about the function. [Custom functions](/docs/features/formulas/custom-functions/) are listed too, under **Custom** unless their metadata names a `category`.

The second step, **Function Arguments**, is a side panel, so the sheet stays usable. Each argument has a field, with its value beside its name; a required one is in bold. An error value shows in red, and so does **Invalid** beside text that is no value or formula. Screen readers announce each result. Click or drag over cells to write their reference into the field you are in. The cell and the formula bar show the formula as it grows, and the panel shows its result. **OK** or Enter stores the formula. **Cancel** or Escape takes the panel's changes back.

On a grid narrower than 600 px, such as a phone's, the panel covers the cells. **Select cells** beside the field shrinks it to that one field until **Done**.

Your code opens the same steps with `grid.actions.insertFunction()`.

The arrow in the name box, or **Alt+Down** in it, lists the names and tables you can go to. As in Excel, the list holds the workbook's names and the active sheet's own from A to Z, then the tables; a name for a constant is left out. Choosing one selects its range, also on another sheet.

The three dots after the name box change its width. Drag them, or move to them with **Tab** and use the arrow keys, **Home** and **End**. The width stays until the page closes. A touch screen has no dots.

`createSpreadsheetShell` shows the whole row. To put it in your own layout, call `createNameBox` and `createFormulaBar` with the same row element; the buttons come with the bar:

```ts prelude="core" partial="requires a grid and its host element" title="The name box and formula bar in your own layout"
import { createFormulaBar, createNameBox } from "@sheetwrite/core/shell";

const row = document.createElement("div");
row.style.display = "flex";
host.before(row);

const nameBox = createNameBox(row, grid);
const formulaBar = createFormulaBar(row, grid);
formulaBar.field.placeholder = "Select a cell";
```

To supply your own editor, see [Custom editors](/docs/features/grid/custom-editors/).

## Clipboard interoperability

Copy and cut always produce TSV, with text exactly as the cells hold it. Where the browser exposes `ClipboardItem`, they also write sanitized `text/html`, and where the browser keeps custom formats (Chromium), Sheetwrite's private `application/x-sheetwrite+json` payload. The HTML contains only escaped table markup, plain cell text, safe `data-sheetwrite-formula` attributes, a bounded style subset, and a random token on the table. No pasted HTML goes into the document.

As in Excel, a copy takes the rows hidden by hand (Hide Rows or a collapsed group) between the selected rows; the rows a filter hides stay out, and so do rows out of order under a view sort ([Copy visible cells only](https://support.microsoft.com/en-us/excel/copy-visible-cells-only)).

A grid keeps its last copy or cut, with formula source and cell styles, in memory. A paste whose clipboard carries that copy's token, in the private payload or in the HTML, pastes it with its formulas and styles, or moves the cells of a cut. This works the same in Chromium, Firefox and Safari, whose clipboards keep only plain text and HTML. A token from another grid, or HTML whose text was changed in another app, pastes as external content.

Other content pastes from the private payload, then sanitized HTML tables, then plain TSV:

- HTML parsing uses an inert `DOMParser` document. It accepts only cell text, safe formula attributes, and supported inline styles.
- External formulas that contain control characters become text.
- TSV handles quoted, multi-line fields, the same as Excel and Google Sheets.
- External text that reads as a formula, such as `=SUM(A1)`, is stored as that text and never runs.

`paste()` keeps supported formula and style data. `pasteValues()` writes resolved literals and drops formulas and styles on purpose.

Paste lands on the top-left cell of the selection. When the selection is a whole multiple of the copied block, the block repeats to fill it and each copy's relative references shift to its own place, as in Excel. A paste of cells copied in the same grid also brings their notes and conditional formats, which replace the target cells' own, as Excel's Paste does.

### Paste Special

Ctrl + Alt + V (Ctrl + Cmd + V on a Mac, as in Excel for Mac), Home › Paste › Paste Special… and the context menu open Excel's Paste Special dialog ([Paste options](https://support.microsoft.com/en-us/excel/paste-options)). Each choice has its letter key, as in Excel: press the underlined letter, alone or with Alt.

| Paste | What lands on the target cells |
| --- | --- |
| All (A) | Everything, as Paste does. |
| Formulas (F) | Formulas and constants; the target cells keep their formats. |
| Values (V) | The copied cells' values; the target cells keep their formats. |
| Formats (T) | Formats and conditional formats; the target cells keep their values. |
| Comments and Notes (C) | Only the notes. |
| Validation (N) | Only the data validation rules. |
| All using Source theme (H) | Everything, as All: a workbook has one theme. |
| All except borders (X) | Everything; the target cells keep their borders. |
| Column widths (W) | Only the copied columns' widths. |
| Formulas and number formats (R) | Formulas and constants with their number formats. |
| Values and number formats (U) | Values with their number formats. |
| All merging conditional formats (G) | Everything; the target cells' conditional formats stay beside the copied ones. |

Four more options change how the cells land:

- **Operation** (None O, Add D, Subtract S, Multiply M, Divide I) combines each copied number with the target cell's. Two numbers give the result. A formula on either side gives a formula, such as `=(5)+20`. A blank counts as 0, text that reads as a number counts as that number, and a cell with other text is left as it is.
- **Skip blanks** (B) leaves a target cell as it is where the copied cell is blank.
- **Transpose** (E) pastes rows as columns. Each formula's relative references shift by the move of its own cell.
- **Paste Link** (L) writes formulas that refer to the copied cells instead of their contents: `=$A$1` for one cell, `=A1` and so on for more, with the sheet's name from another sheet (`=Data!A1`).

Home › Paste and the context menu's Paste Options row also offer the common choices in one click: Paste, Values, Formulas, Formatting, Transpose and Paste Link.

As in Excel, a pasted block writes into consecutive sheet rows, the rows a filter or Hide Rows hides included, and the grid says so. After such a paste the Paste Options row also offers **Paste into visible rows only**, which pastes the same cells again on the shown rows only, as one undo step. See [AutoFilter](/docs/features/data/autofilter/#copy-cut-and-fill-in-a-filtered-list).

From code, `grid.actions.pasteSpecial(options)` pastes without the dialog, with the names of Excel's `Range.PasteSpecial`:

```ts prelude="core" partial="requires surrounding host state" title="Add the copied numbers to the selected cells"
await grid.actions.pasteSpecial({ paste: "values", operation: "add" });
await grid.actions.pasteSpecial({ transpose: true, skipBlanks: true });
await grid.actions.pasteSpecial({ ask: true }); // the dialog chooses, as Ctrl+Alt+V
```

Cells copied from another application or another grid paste their values and formats: the dialog shows Comments and Notes, Validation, Column widths and Paste Link disabled, as their notes, rules and widths are unknown. The code of Paste Special and its dialog loads the first time it is used, while the clipboard is read. As in Excel, Paste Special is not available while a cut waits for its paste; it resolves `"empty"`. Each paste is one undo step and reaches collaborators as one change.

### Pictures on the clipboard

An image on the clipboard pastes as a picture at the active cell, as in Excel: a screenshot, an image copied in a browser or another application, or a picture copied in the grid. It keeps its own size, scaled down to fit the visible cells, moves with its cell, and is selected. When copied cells bring an image of themselves, as Excel's and Google Sheets' do, their table or tab-separated text pastes instead. Paste Special pastes an image as a picture too; Paste Values ignores it. The image is checked as a picked file is: PNG, JPEG, GIF, WebP, BMP or SVG, up to 5 MB and 16,384 pixels a side, read in full before it is placed. Anything else pastes nothing and says why.

With a picture selected, Copy (Ctrl + C) writes its image to the clipboard as PNG, which other applications paste, and Cut (Ctrl + X) does the same and removes the picture. A paste in the same grid places the picture again with its alt text, its anchor mode and its size; where the browser keeps custom formats (Chromium), a token tells the grid its own copy, and elsewhere the image pastes as a new picture. Copying a picture ends a cell cut. Paste (Ctrl + V) with a picture selected pastes at the active cell.

### Cut and paste moves cells

Cut and paste works as in Excel ([Move or copy cells and cell contents](https://support.microsoft.com/en-us/office/move-or-copy-cells-and-cell-contents-803d65eb-6a3e-4534-8c6f-ff12d1c4139e)):

- Cut changes nothing. It writes the cells to the system clipboard and marks them with a moving dashed border (still dashes when the user asks for reduced motion).
- Paste moves the cells to the top-left cell of the selection, on this sheet or another one: values, formulas, formats, notes, hyperlinks and merged cells. The cells it leaves are emptied, and the cells it lands on are replaced.
- Validation and conditional-format rules whose range lies inside the cut cells move with them. A conditional-format formula follows the moved cells as a moved formula does. A rule whose whole range the paste lands on goes; a rule the paste covers only in part keeps its range.
- Every formula, defined name and chart that refers to a moved cell now refers to its new place. A reference to a cell that the paste replaced becomes `#REF!`.
- A formula inside the moved block keeps pointing at the same cells: its relative references do not shift as they do after a copy.
- A range that the block covers only in part changes only when the block holds a whole edge of it and moves along it, as in Excel: with `=SUM(A1:A10)`, moving A10 to A15 gives `=SUM(A1:A15)`.
- The move is one `moveCells` operation, so it is one undo step and reaches collaborators as one change.

The cut ends without a move when the user presses Esc, starts an edit, makes any other change, copies or cuts again, or when a change moves rows or cells on its sheet. A cut that was pasted or ended does not paste again; `paste()` resolves `"empty"`. When the clipboard holds something else by the time of the paste, for example text copied in another app, the paste is a plain paste and the cut ends. Pasting the cut in another app gives its values and leaves the cells in place.

As in Excel, where Paste Special is not available after a cut, `pasteValues()` and `pasteSpecial()` do nothing while a cut waits; they resolve `"empty"` and the cut stays. A move that would cut through a merged cell, a table, a pivot table or a spill range changes nothing, and so does a paste whose rows a sorted view splits.

### Report the clipboard outcome

`grid.actions.copy/cut/paste/pasteValues/pasteSpecial` return `Promise<ClipboardOutcome>` and never reject:

```ts prelude="core" partial="requires surrounding host state" title="Tell the user when paste is blocked"
const outcome = await grid.actions.paste();
if (outcome === "blocked") console.warn("Allow clipboard access to paste.");
```

| Outcome | Meaning |
| --- | --- |
| `"done"` | The action completed. |
| `"unsupported"` | The Clipboard API, or the method it needs, is missing. Examples: a non-secure context, or Firefox `readText`. |
| `"blocked"` | The browser rejected the request, usually because of a permissions policy or missing user activation. |
| `"empty"` | There is nothing to act on: no focused selection, an empty clipboard, or paste on a read-only grid. |
| `"rejected"` | The grid refused the paste, so nothing was pasted: a protected range, your app's paste check, a document limit, or a clipboard with more rows, columns, cells or text than a paste may have. The grid tells the user why, for example "Nothing was pasted: this paste has 16,385 columns, and a paste can have at most 16,384.", and fires `mutation-rejected` for a refused change. |

Custom UI can show the outcome without tripping global error monitoring.

## Undo and redo

`grid.undo()` and `grid.redo()` (and Ctrl/Cmd + Z, Ctrl/Cmd + Shift + Z or Ctrl/Cmd + Y) step through the recorded transactions. As in Excel, each step selects the cells it changes and scrolls to them. A step that changes cells only on another sheet makes that sheet active first, so the change is in view; undoing a row, column or object edit keeps the selection. Remote operations from a `SyncCoordinator` do not create undo entries.

Each sheet keeps its selection and scroll position: going back to a sheet shows them again, and a sheet shown for the first time has A1 selected, as in Excel. Clicking a sheet tab gives the keyboard to the sheet, so Ctrl/Cmd + Z and the other keys act on it at once.

After each undo or redo, the cells it changed flash for a moment, and the grid emits `history-step` with the step's direction, its name as Excel's undo list gives it ("Typing", "Paste", "Insert Rows") and the range it changed, in sheet rows. The [status bar](/docs/features/grid/status-bar/) shows it as `Undo: Paste in B2:D9`. When someone else has deleted cells of the step, undo leaves those out and the event has `shortened: true`; when all of them are gone, the step changes nothing, and the status bar says that it was skipped. Undo and redo also leave a cell alone that someone else has changed since: the event counts them in `spared`, and the status bar shows `Undo: Paste in B2:D9, except 2 cells someone else has changed since`. Undo of inserted rows or of a cut can't leave out one cell, so it is refused while someone else's contents are in the way; the message names the cell. If you undo again and the same thing is in the way, the step is given up, so that you can still undo the ones before it. Excel changes the cells silently; the flash and the name show what changed and what the step was, even over many cells.

History keeps at most 200 entries and 256 MiB of retained range snapshots, about twenty million-cell clears. When it passes either limit, it drops its oldest entries. The newest entry always stays undoable. The 256 MiB limit counts the snapshot bytes that the engine reports. It is not a limit on total process memory: it leaves out the copies of parsed formulas and the undo/redo data kept in JavaScript, which only the 200-entry limit bounds.

### Undo a large clear

Undo of a large clear restores every old cell. The grid restores the saved range directly from its packed engine snapshot. When the restore is larger than one transaction allows, the Grid sends one compressed `restoreBlock` operation. If that still needs more than one server version, it uses an atomic batch, which needs `PersistenceAdapter.commitBatch`. See [Large undo and atomic batches](/docs/features/collaboration/#large-undo-and-atomic-batches).

If the restore is above the batch ceilings, cannot be split, or needs a `commitBatch` that the adapter does not have, `grid.undo()` changes nothing. The Grid emits `mutation-rejected` with a `resource-limit` issue and removes that entry from the history, so older edits can still be undone. Show the reason to the user:

```ts prelude="core" partial="requires surrounding host state" title="Report an undo that is too large"
grid.on("mutation-rejected", ({ issues }) => {
  for (const issue of issues) {
    if (issue.kind === "resource-limit") {
      console.warn(`Not undone: ${issue.resource} ${issue.actual} is above ${issue.max}.`);
    }
  }
});
```

## Options

| Option or method | Effect |
| --- | --- |
| `readOnly: true` | Turns off every mutating interaction: editing, clearing, fill, paste, and restyling. Navigation and selection still work. |
| `config.keyboard.bindings` | Rebinds `copy`, `cut`, `paste`, `pasteValues`, `pasteSpecial`, `undo` and `redo`. See [Rebind an action](/docs/features/grid/selection-and-keyboard/#rebind-an-action). |
| `grid.beginEdit(row, col, initial?, selectAll?)` | Opens the editor at a view cell, optionally with seed text or with all text selected. |
| `datePicker` | The [date and time picker](#date-and-time-picker): `true` (default), `false`, `{ weekNumbers }` to number its weeks, or a `CellEditor` that edits date and time cells instead. |
| `grid.actions.paste()` / `pasteValues()` | Paste with formulas and styles, or values only. |
| `grid.actions.pasteSpecial(options?)` | Excel's Paste Special: `paste`, `operation`, `skipBlanks`, `transpose`, `link`, or `ask` for the dialog. |
| `grid.undo()` / `grid.redo()` | Step back or forward one transaction. |

## Edge cases and limits

- Stock, validation, and custom editors keep the underlying document cell while sorting or filtering changes its visible position. Completion writes that same cell, not the row that now occupies the old position.
- If the edited cell leaves the view, or the sheet structure changes, the grid cancels the editor.
- Paste does nothing when `readOnly` is on; it resolves `"empty"`.
- Cut on a read-only grid copies: nothing is marked or moved.
- A paste that runs past the sheet's last row or column adds the rows and columns it needs. A moved cut adds the rows it needs. Both happen in the same undo step, as in Excel.
- A sheet holds at most 1,048,576 rows (`maxRowsPerSheet`), as in Excel. A paste that would end past them changes nothing and resolves `"rejected"`. The grid says why, for example "Nothing was pasted: Data cannot grow to 1,048,580 rows: the limit is 1,048,576."
- Under a view sort, and with Paste into visible rows only, the rows are the view's, so the sheet cannot grow under them. A block taller than the rows left from the selected cell down changes nothing, and the grid says why ("the paste has 3 rows, but only 2 visible rows are left from the selected cell down"). A refused Paste into visible rows only keeps the paste it would have replaced.
- An undo that is too large to send changes nothing and leaves the history; see [Undo a large clear](#undo-a-large-clear).

## See also

- [Selection and keyboard](/docs/features/grid/selection-and-keyboard/)
- [Validation, protection and notes](/docs/features/data/validation-protection-and-notes/): rules that every edit passes through, and how a paste lands the copied cells' rules
- [Collaboration](/docs/features/collaboration/)
- [`GridActions` API](/docs/api/core/grid-actions/)
