import type { Notices } from "#grid/notices";
import { TEXTS } from "#grid/texts";
import type { EditResult } from "#workbook/types";
import type { Workbook } from "#workbook/workbook";

export type CommandResult = Pick<EditResult, "status" | "problems">;

/** What a command works on: the workbook that was shown when it began. */
export interface CommandContext {
  readonly workbook: Workbook;
  readonly notices: Notices;
}

const COMMANDS = {
  undo: ({ workbook }: CommandContext): Promise<CommandResult> => workbook.undo(),
};

/** An edit that throws answers like a refused one, so that nobody waits forever or loses a text. */
export async function answerOf(asked: Promise<CommandResult>): Promise<CommandResult> {
  try {
    return await asked;
  } catch (error) {
    reportError(error);
    const message = TEXTS.notices.didNotFinish;
    return {
      status: "refused",
      problems: [{ code: "internal-fault", severity: "error", count: 1, message, hint: "" }],
    };
  }
}

/** Keys, menus and the app all come through here, so that no refusal stays silent. */
export async function runCommand(
  name: keyof typeof COMMANDS,
  context: CommandContext,
): Promise<CommandResult> {
  const result = await answerOf(COMMANDS[name](context));
  for (const problem of result.problems) context.notices.show(problem.message, [problem]);
  return result;
}
