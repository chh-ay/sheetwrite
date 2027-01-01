/** Everything that a person reads or hears from the grid. */
export const TEXTS = {
  grid: { label: "Spreadsheet" },
  editor: { label: "Cell {cell}", labelInSelection: "Cell {cell}, {cells} selected" },
  notices: {
    label: "Messages",
    notEntered: "“{text}” was not entered.",
    cellsMoved:
      "“{text}” was not entered, because the cells have moved or been merged since you began to type.",
    selectionMoved:
      "Nothing was changed, because the cells have moved or been merged since you selected them. Select them again.",
    afterRefused: "“{text}” was not entered, because the formula before it was refused.",
    didNotFinish: "The change did not finish.",
    editAgain: "Edit again",
    enterHere: "Enter in the selected cell",
    pasteOthers: "Paste into the other cells",
    dismiss: "Dismiss",
    notPasted: "Nothing was pasted, because the formula before it was refused.",
    pasteTooLarge: "This is too much to paste at once.",
  },
} as const;

/** Puts `values` in place of their names in braces. */
export function fillText(text: string, values: Readonly<Record<string, string>>): string {
  return text.replace(/\{(\w+)\}/g, (placeholder, name: string) => values[name] ?? placeholder);
}
