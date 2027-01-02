/** Everything that a person reads or hears from the grid. */
export const TEXTS = {
  grid: { label: "Spreadsheet" },
  editor: { label: "Cell {cell}", labelInSelection: "Cell {cell}, {cells} selected" },
  questions: {
    ok: "OK",
    cancel: "Cancel",
    insertCells: {
      title: "Insert",
      choices: {
        right: "Shift cells right",
        down: "Shift cells down",
        rows: "Entire row",
        columns: "Entire column",
      },
    },
    deleteCells: {
      title: "Delete",
      choices: {
        left: "Shift cells left",
        up: "Shift cells up",
        rows: "Entire row",
        columns: "Entire column",
      },
    },
  },
  notices: {
    label: "Messages",
    notEntered: "“{text}” was not entered.",
    cellsMoved: "“{text}” was not entered, because its cell may be another one now.",
    selectionMoved:
      "Nothing was changed, because the selected cells may be others now. Select them again.",
    afterRefused: "“{text}” was not entered, because the formula before it was refused.",
    didNotFinish: "The change did not finish.",
    editAgain: "Edit again",
    enterHere: "Enter in the selected cell",
    pasteOthers: "Paste into the other cells",
    dismiss: "Dismiss",
    notPasted: "Nothing was pasted, because the formula before it was refused.",
    pasteTooLarge: "This is too much to paste at once.",
    reopened:
      "The workbook had to be opened again. It is as it was on {time}; {count} changes made after that are missing.",
    reopenedWithoutOne:
      "The workbook had to be opened again. It is as it was on {time}; one change made after that is missing.",
    cantReopen:
      "The workbook has stopped and can't be opened again. What you see is its last picture.",
  },
} as const;

/** Puts `values` in place of their names in braces. */
export function fillText(text: string, values: Readonly<Record<string, string>>): string {
  return text.replace(/\{(\w+)\}/g, (placeholder, name: string) => values[name] ?? placeholder);
}
