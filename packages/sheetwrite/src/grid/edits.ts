import type { NoticeContent, Notices } from "#grid/notices";
import { TEXTS } from "#grid/texts";
import type { EditResult } from "#workbook/types";

export type CommandResult = Pick<EditResult, "status" | "problems">;

export const CHANGED: CommandResult = { status: "changed", problems: [] };
export const UNCHANGED: CommandResult = { status: "unchanged", problems: [] };

/** Every change that a grid asks for, until it's answered. */
export class Edits {
  readonly #notices: Notices;
  readonly #waiting = new Set<Promise<CommandResult>>();
  #refusedCount = 0;

  constructor(notices: Notices) {
    this.#notices = notices;
  }

  get areWaiting(): boolean {
    return this.#waiting.size > 0;
  }

  /** Whoever waits for several answers sees by this number whether one of them was a no. */
  get refusedCount(): number {
    return this.#refusedCount;
  }

  /** Tells the problems of the answer in one notice, so that nothing stays silent. */
  async make(
    asked: Promise<CommandResult>,
    noticeOf: (result: CommandResult) => NoticeContent | null = problemsOf,
  ): Promise<CommandResult> {
    const answer = answerOf(asked).then((result) => {
      if (result.status === "refused") this.#refusedCount += 1;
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

  /** Waits for all that were asked for until now. */
  async settle(): Promise<void> {
    await Promise.all(this.#waiting);
  }
}

export function problemsOf({ problems }: CommandResult): NoticeContent | null {
  if (problems.length === 0) return null;
  return { message: problems.map(({ message }) => message).join(" "), problems };
}

/** For a change of selected cells. If they have moved since, the person has to choose anew. */
export function problemsOfSelection(
  result: CommandResult,
  haveCellsMoved: boolean,
): NoticeContent | null {
  const told = problemsOf(result);
  if (!told || result.status !== "refused" || !haveCellsMoved) return told;
  return { ...told, message: TEXTS.notices.selectionMoved };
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
