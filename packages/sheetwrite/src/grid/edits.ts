import type { NoticeContent, Notices } from "#grid/notices";
import { TEXTS } from "#grid/texts";
import type { EditResult } from "#workbook/types";

export type CommandResult = Pick<EditResult, "status" | "problems">;

/** Every change that a grid asks for, until it's answered. */
export class Edits {
  readonly #notices: Notices;
  readonly #waiting = new Set<Promise<CommandResult>>();

  constructor(notices: Notices) {
    this.#notices = notices;
  }

  get areWaiting(): boolean {
    return this.#waiting.size > 0;
  }

  /** Tells the problems of the answer in one notice, so that nothing stays silent. */
  async make(
    asked: Promise<CommandResult>,
    noticeOf: (result: CommandResult) => NoticeContent | null = problemsOf,
  ): Promise<CommandResult> {
    const answer = answerOf(asked).then((result) => {
      const notice = noticeOf(result);
      if (notice) this.#notices.add(notice);
      return result;
    });

    this.#waiting.add(answer);
    try {
      return await answer;
    } finally {
      this.#waiting.delete(answer);
    }
  }

  /** Waits for all that were asked for until now. Tells whether none was refused. */
  async settle(): Promise<boolean> {
    const answers = await Promise.all(this.#waiting);
    return answers.every(({ status }) => status !== "refused");
  }
}

export function problemsOf({ problems }: CommandResult): NoticeContent | null {
  if (problems.length === 0) return null;
  return { message: problems.map(({ message }) => message).join(" "), problems };
}

/** One that throws answers like a refused one, so that nobody waits forever or loses a text. */
async function answerOf(asked: Promise<CommandResult>): Promise<CommandResult> {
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
