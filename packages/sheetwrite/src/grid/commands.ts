import type { CommandResult } from "#grid/edits";
import type { PaintedStyle } from "#grid/paint/theme";
import { everything, type Step, wholeLines } from "#grid/selection";
import type { Edit } from "#workbook/edit";
import type { Color, Style } from "#workbook/types";
import type { Workbook } from "#workbook/workbook";

/** What an edit of the selected cells is made from, when its turn has come. */
interface EditedCells {
  /** Such as `Data!B2:C3,E:E`. */
  readonly target: string;
  /** How the active cell looks. */
  readonly look: PaintedStyle;
  readonly value: unknown;
}

interface CommandContext {
  readonly workbook: Workbook;
  select(step: Step): void;
}

/** One that changes cells only says its edits. Whoever runs it sees to the rest. */
export type Command = {
  readonly id: string;
  readonly keys?: readonly string[];
} & (
  | { edits(cells: EditedCells): readonly Edit[] }
  | { run(context: CommandContext): CommandResult | Promise<CommandResult> }
);

const DONE: CommandResult = { status: "changed", problems: [] };

const selecting = (id: string, step: Step, keys: readonly string[]): Command => ({
  id,
  keys,
  run({ select }) {
    select(step);
    return DONE;
  },
});

const styling = (
  id: string,
  styleOf: (cells: EditedCells) => Style,
  keys: readonly string[] = [],
): Command => ({
  id,
  keys,
  edits: (cells) => [{ action: "setCellStyle", target: cells.target, style: styleOf(cells) }],
});

/** Keys, menus, the ribbon and the app all read this list. */
const COMMANDS: readonly Command[] = [
  { id: "undo", keys: ["Mod+z"], run: ({ workbook }) => workbook.undo() },
  { id: "redo", keys: ["Mod+y", "Mod+Shift+z"], run: ({ workbook }) => workbook.redo() },
  selecting("selectAll", everything, ["Mod+a"]),
  selecting("selectColumns", wholeLines("columns"), ["Mod+Space"]),
  selecting("selectRows", wholeLines("rows"), ["Shift+Space"]),
  {
    id: "clearContents",
    keys: ["Delete"],
    edits: ({ target }) => [{ action: "clearCells", target, parts: ["content"] }],
  },
  styling("bold", ({ look }) => ({ font: { bold: !look.bold } }), ["Mod+b", "Mod+2"]),
  styling("italic", ({ look }) => ({ font: { italic: !look.italic } }), ["Mod+i", "Mod+3"]),
  styling(
    "underline",
    ({ look }) => ({ font: { underline: look.underline ? "none" : "single" } }),
    ["Mod+u", "Mod+4"],
  ),
  styling("strikethrough", ({ look }) => ({ font: { strikethrough: !look.strikethrough } }), [
    "Mod+5",
  ]),
  styling("fontFamily", ({ value }) => ({ font: { name: value as string } })),
  styling("fontSize", ({ value }) => ({ font: { size: value as number } })),
  styling("fontColor", ({ value }) => ({ font: { color: value as Color } })),
  styling("fillColor", ({ value }) => ({
    fill: value === null ? { none: true } : { solid: value as Color },
  })),
  styling("numberFormat", ({ value }) => ({ numberFormat: { code: value as string } })),
  styling("alignLeft", () => ({ alignment: { horizontal: "left" } })),
  styling("alignCenter", () => ({ alignment: { horizontal: "center" } })),
  styling("alignRight", () => ({ alignment: { horizontal: "right" } })),
  styling("alignTop", () => ({ alignment: { vertical: "top" } })),
  styling("alignMiddle", () => ({ alignment: { vertical: "center" } })),
  styling("alignBottom", () => ({ alignment: { vertical: "bottom" } })),
];

const BY_ID = new Map(COMMANDS.map((command) => [command.id, command]));
const BY_KEY = new Map(
  COMMANDS.flatMap((command) => (command.keys ?? []).map((key) => [key, command.id] as const)),
);

export function commandWithId(id: string): Command {
  const command = BY_ID.get(id);
  if (!command) throw new Error(`There is no command ${id}.`);
  return command;
}

export function commandOfKey(event: KeyboardEvent): string | undefined {
  return BY_KEY.get(keyName(event));
}

/** Such as `Mod+Shift+z`, where `Mod` is Ctrl or Cmd. */
export function keyName({ key, shiftKey, altKey, ctrlKey, metaKey }: KeyboardEvent): string {
  const name = key === " " ? "Space" : key;
  return [
    ...(ctrlKey || metaKey ? ["Mod"] : []),
    ...(altKey ? ["Alt"] : []),
    ...(shiftKey ? ["Shift"] : []),
    // Caps Lock and Shift make capitals of letters.
    name.length === 1 ? name.toLowerCase() : name,
  ].join("+");
}
