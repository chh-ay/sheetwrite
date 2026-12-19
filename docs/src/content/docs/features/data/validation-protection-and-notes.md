---
title: Validation, protection and notes
description: Restrict what users can enter, protect ranges from local edits, and attach plain-text notes to cells.
---

Validation rules check what users type, as Excel's Data Validation does. Protected ranges refuse local edits, and notes attach plain text to a cell.

```ts prelude="core" partial="requires an initialized grid with the rows shown below" title="A list rule, a protected header row, and a note"
grid.setValidationRule({
  id: "status",
  range: { sheet: "sheet1", start: { row: 1, col: 2 }, end: { row: 99, col: 2 } },
  condition: { kind: "list", values: ["Open", "Closed"] },
  policy: "reject",
  helpText: "Choose Open or Closed.",
});
grid.setProtectedRange({
  id: "header",
  range: { sheet: "sheet1", start: { row: 0, col: 0 }, end: { row: 0, col: 9 } },
  label: "Header row",
});
grid.setProtectionResolver(() => "deny", "atomic");
grid.setNote({ sheet: "sheet1", row: 1, col: 0 }, "Checked by finance");
```

<div class="sw-grid-result" data-selected="C2" data-notes="A2" data-lists="C2:C3">

| <strong>Invoice</strong> | <strong>Amount</strong> | <strong>Status</strong> |
| --- | ---: | --- |
| INV-001 | 120 | Open |
| INV-002 | 80 | Closed |

<dl>
<dt>C2:C100 · list validation</dt><dd>Open or Closed. Other values are rejected; an attempted “Pending” leaves C2 as Open.</dd>
<dt>A1:J1 · protected header</dt><dd>Local edits denied. Atomic mode rejects the whole transaction.</dd>
<dt>A2 · note</dt><dd>Checked by finance</dd>
</dl>

<figcaption>Result: the rules applied to the existing invoice rows. As in the grid, the amber corner marks the note and the arrow marks a list cell.</figcaption>

</div>

The setup has ten columns and at least 100 rows; A1:C3 contain the invoice data shown above. The code adds the rules and notes, not those input values. The result also shows what stays in C2 after an invalid local edit. `grid.getNote({ sheet: "sheet1", row: 1, col: 0 })` returns `"Checked by finance"`.

**Try it live:** [Data tools showcase](/showcases/data-tools/) — try an invalid units value or a protected order-ID edit, and inspect the validation/protection feedback. Its rules differ from this invoice example.

**Full setup:** create and initialize the grid with [Your first grid](/docs/start/first-grid/), using the sheet dimensions and input rows described above, then apply this snippet.

## Validation

`DataValidationRule` covers Excel's Allow choices: any value, whole number and decimal (`number`), list, date, time, text length and custom, and a checkbox. A rule has a stable ID, a range, a `reject` / `warn` / `allow` policy, optional blank handling, and Excel's Error Alert and Input Message.

### The Data Validation dialog

**Data › Data Validation** opens Excel's dialog for the selection, with its three tabs: Settings (Allow, Data, the bounds, Source, In-cell dropdown, Formula, Ignore blank), Input Message and Error Alert. The command is `grid.actions.dataValidation()`.

- **OK** applies the rule to the selected cells as one undoable step. Selected cells that belonged to a larger rule leave it, and the rest of that rule stays.
- **Apply these changes to all other cells with the same settings** changes the whole rule instead.
- **Clear All**, then OK, removes the rule.
- When the selection holds several kinds of rule, or cells with and without one, Excel's question comes first.

### Lists, bounds and custom rules

A list's `source` is what Excel's Source box takes: a range such as `"=$H$2:$H$5"` or `"=Lists!$A$1:$A$9"`, or a defined name such as `"=Regions"`. The list shows the cells' current values, so it follows edits to them. Its references follow inserted and deleted rows and columns.

Bounds can be formulas too (`"=B1"`, `"=TODAY()"`). A custom rule passes a value when its formula is TRUE with the value in the cell: `"=COUNTIF($A:$A,A1)=1"` refuses duplicates. Formulas are relative to the rule's top-left cell, and text matches list items without case, as in Excel.

When a sheet is renamed, the rule formulas that name it take the new name, as in Excel: after `Lists` becomes `Pick Lists`, the source `"=Lists!$A$1:$A$9"` reads `"='Pick Lists'!$A$1:$A$9"`. When a sheet is removed, the references to it in the rules of other sheets become `#REF!`: that source becomes `"=#REF!"`. Undo restores the formulas in both cases.

### The dropdown list

A selected cell of a list rule shows a dropdown arrow just right of it, as in Excel. The arrow and Alt+Down open the list, an ARIA `combobox` with a `listbox`, with the cell's value highlighted; the cell keeps showing its value, as in Excel. Typing, in the cell or with the list open, replaces the value as in Excel, and keeps only the items that contain the typed text, ignoring case, as Excel's AutoComplete for dropdown lists does.

| Key | Result |
| --- | --- |
| Up, Down | Highlight an item. |
| Enter | Store the highlighted item. With none highlighted, store the item the text names, or the text as typed, which the rule then checks. |
| Tab | Store the item and move on. |
| Escape | Close the list and keep the cell as it was. |
| F2, double-click | Edit the cell's text, as in Excel. |

Checkbox rules open a real ARIA `checkbox`; Space toggles it.

### Error alerts and input messages

A typed value that fails a rule shows Excel's error alert before it is stored. A formula is checked by its result. The alert's title is `errorTitle` and its message is `helpText`. A rule without them shows Excel's default title and message, followed by what the rule allows, with its bounds in the cell's number format.

| Rule | Alert and its buttons |
| --- | --- |
| `reject` | **Stop.** Retry returns to the entry with its text selected; Cancel drops it. |
| `warn` | **Warning.** Yes keeps the value; No returns to the entry; Cancel drops it. |
| `warn` with `errorStyle: "information"` | **Information.** OK keeps the value; Cancel drops it. |
| `allow` | **None,** as with Excel's alert turned off: the value is stored as typed. |

While a cell of a rule is selected, the rule's `inputTitle` and `inputMessage` show in a box below it, as in Excel, unless `showInputMessage` is `false`. Screen readers hear the input message as the cell's description.

### Paste and validation

Typing, clearing and changes your code makes pass through the same validation check. A paste works as Excel's does: its values land unchecked, and the cells it covers take the copied cells' rules in place of their own. Paste Values, and a paste from outside the grid, keep the target's rules.

A fill works as in Excel. The fill handle, Ctrl/Cmd + D and Ctrl/Cmd + R land their values unchecked. Each filled cell takes the rules of the source cell it repeats, in place of its own. A rule over the whole source extends over the filled cells. Copy Cells, Fill Series and Fill Without Formatting in Auto Fill Options do the same, because Excel counts a cell's validation with its value. Fill Formatting Only keeps the filled cells' own rules. `paste.keepValidation` applies to pastes only.

With `GridConfig.paste.keepValidation: true`, a paste keeps the target's rules instead, and checks the values:

- a value a `reject` rule refuses is not pasted;
- a value a `warn` rule refuses lands;
- the status bar names both kinds of cell, such as "2 cells refused: B4, B7. 1 cell outside the rules: B9.", with a **Select them** button.

This goes beyond Excel: a dropdown list keeps working after a paste, and the user sees at once which pasted values did not fit.

## Protection

A `ProtectedRange` is saved with the workbook and enforced in the browser. Local edits to it are refused by default; your own `ProtectionResolver` can allow them. Atomic mode rejects the whole transaction. Partial mode applies the allowed operations and reports the rest. With no resolver, every local edit to a protected range is refused.

The resolver answers once for each protected range an operation touches. A paste, a range write or Clear Contents is one operation, so `"deny"` refuses all of its rows. To lock some rows only, answer `"retry-rows"`. The store then asks again for each row that the operation changes inside that range, with that row's slice as `request.operation`:

- It writes the rows that every protected range allows.
- It reports one protection issue for each run of rows that one range denies. The issue's `range` holds the denied cells. When two ranges deny the same row, each reports its own issue.
- Undo and redo restore and write those rows only.
- Validation warnings stay for the rows that are written.
- Under the atomic policy, one denied row refuses the whole transaction.

```ts compile title="Lock rows by their content"
import type { ProtectionResolver } from "@sheetwrite/core";

declare function isLocked(row: number): boolean;

export const lockedRows: ProtectionResolver = ({ operation }) => {
  if (!("range" in operation)) return "deny";
  const { start, end } = operation.range;
  if (start.row !== end.row) return "retry-rows";
  return isLocked(start.row) ? "deny" : "allow";
};
```

Only a value write (`setBlock`, `setRange`) or a clear (`clearRange`) can be retried. For any other operation, `"retry-rows"` is `"deny"`. It is also `"deny"` when another protected range denies the operation, or when the operation has a validation error or writes into a pivot table's output. Those refuse the whole operation. A paste, a fill, undo and redo skip the store's validation, so for them only protection and pivot output can refuse a row. A row answer other than `"allow"` is `"deny"`.

## Many rules at once

Give a sheet its rules with the sheet: `validationRules` and `protectedRanges` on the `Sheet` you pass to `createGrid` load with it. Each `setValidationRule` or `setProtectedRange` call is a transaction of its own, with its own undo step and `change` event. When the rules arrive after the grid exists, put them in one `applyTransaction`:

```ts prelude="core" partial="requires an initialized grid with the rows shown above" title="Lock several rows in one transaction"
const locked = [4, 9, 15].map((row) => ({
  id: `locked-${row}`,
  range: { sheet: "sheet1", start: { row, col: 0 }, end: { row, col: 9 } },
  label: "Completed",
}));
grid.applyTransaction({
  patches: locked.map((protectedRange) => ({
    op: "setProtectedRange" as const,
    sheet: "sheet1",
    protectedRange,
  })),
});
```

In the cold-start benchmark, a 2,000-row sheet with 2 list rules and 600 protected ranges, the rules on the sheet added about 2 ms to `createGrid`. Set after it, they delayed the first frame with values by 18 ms in one `applyTransaction` and by 43 ms with one call per rule (medians of 10 and 15 rounds on one Linux laptop).

## Notes

Plain-text notes use `setNote(addr, text)` and `getNote(addr)`. The focused cell's note is its ARIA description. Notes serialize, rebase with structural edits, take part in undo and redo, and are saved in XLSX files and read back.

Users add and edit notes as in Excel: **New Note** on the cell's context menu, Shift+F2, or Review › Notes. The note editor opens beside its cell, to the right or else to the left. On a phone, where neither side has room, it opens under the cell, or over it near the bottom of the screen, so it never covers the cell. Its accessible name is the cell's reference, such as "Note for B2". Ctrl or Cmd+Enter or leaving the editor saves the note; Escape cancels.

Review › Notes has Excel's note commands:

- **New Note** opens the note editor on the active cell.
- **Previous Note** and **Next Note** select the note before or after the active cell and open its editor. They go through each sheet by rows, then on to the next sheet, and wrap around at the end of the workbook. Hidden sheets are skipped. A read-only grid shows the note instead.
- **Show/Hide Note** keeps the active cell's note on screen beside its cell, or stops keeping it there. It is also on the context menu of a cell with a note.
- **Show All Notes** keeps every note on screen.

Your code can run them with `grid.actions.editNote()`, `previousNote()`, `nextNote()`, `showHideNote()` and `showAllNotes()`. The command states `showHideNote` and `showAllNotes` say whether the notes are shown.

As in Excel, a shown note is saved with the workbook. Show/Hide Note sets the note's `visible` (`CellNote.visible`) as one undoable change, which collaborators receive. XLSX export writes it as Excel does, with `<x:Visible/>` in the note's VML shape, and import reads it, so a note shown in Excel shows here. Editing a note's text keeps it shown or hidden. Show All Notes is a display setting, as in Excel: it lasts for the session and is not saved.

## Options

| Field or API | Values | Effect |
| --- | --- | --- |
| `DataValidationRule.condition.kind` | `any`, `list`, `number`, `date`, `time`, `textLength`, `custom`, `checkbox` | The kind of check. |
| `condition.source` (list) / `condition.formula` (custom) | formula with `=` | A list from a range or defined name; a custom check. |
| `DataValidationRule.inCellDropdown` | `boolean` | A list rule's dropdown arrow and list; `true` unless you turn it off. |
| `DataValidationRule.policy` | `"reject"`, `"warn"`, `"allow"` | What happens to a value that fails the check. |
| `DataValidationRule.allowBlank` | `boolean` | Blank cells are allowed unless you turn this off. |
| `DataValidationRule.errorStyle` | `"stop"`, `"warning"`, `"information"` | The error alert's style: `stop` for `reject`, `warning` (default) or `information` for `warn`. |
| `DataValidationRule.errorTitle` / `helpText` | `string` | The error alert's title (32 characters at most) and message (255). |
| `DataValidationRule.inputTitle` / `inputMessage` | `string` | The input message's title and text, shown in a box below a selected cell. |
| `DataValidationRule.showInputMessage` | `boolean` | Show the input message; `true` unless you turn it off. |
| `ProtectedRange.label` / `permissionKey` | `string` | Optional metadata for the resolver and UI. |
| `GridOptions.protectionResolver` / `grid.setProtectionResolver(resolver, mode?)` | `(request) => ProtectionDecision` (`"allow" \| "deny" \| "retry-rows"`) | Decides each local write to a protected range. |
| `GridOptions.mutationPolicy` | `"atomic"`, `"partial"` | Reject the whole transaction, or skip only the denied operations. With `"retry-rows"`, skip only the denied rows of a paste, range write or clear. |
| `grid.setNote(addr, text)` | `string`, or `null` to remove | Set or remove a cell's note; a note keeps its visibility. |
| `{ op: "setNote", addr, text, visible }` | `visible`: `boolean` | Show or hide the note beside its cell; left out, the note keeps its visibility and a new note is hidden. |

Sheets can also carry `validationRules`, `protectedRanges` and `notes` in the workbook. See [DataValidationRule](/docs/api/core/data-validation-rule/), [ProtectedRange](/docs/api/core/protected-range/) and [ProtectionResolver](/docs/api/core/protection-resolver/).

## Edge cases and limits

- Remote operations bypass the protection policy. Protection is client UX, not authorization: a server must enforce its own authorization.
- Validation applies to typing, clearing and changes your code makes. A paste or a fill lands its values unchecked, as in Excel, unless `paste.keepValidation` is on for a paste.

## See also

- [Editing and clipboard](/docs/features/grid/editing-and-clipboard/)
- [Collaboration](/docs/features/collaboration/)
- [Accessibility](/docs/features/accessibility/)
