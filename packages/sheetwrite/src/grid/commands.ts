import type { CommandResult, Edits } from "#grid/edits";
import type { Workbook } from "#workbook/workbook";

/** What a command works on: the workbook that was shown when it began. */
interface CommandContext {
  readonly workbook: Workbook;
  readonly edits: Edits;
}

const COMMANDS = {
  undo: ({ workbook, edits }: CommandContext): Promise<CommandResult> =>
    edits.make(workbook.undo()),
};

/** Keys, menus and the app all come through here. */
export function runCommand(
  name: keyof typeof COMMANDS,
  context: CommandContext,
): Promise<CommandResult> {
  return COMMANDS[name](context);
}
