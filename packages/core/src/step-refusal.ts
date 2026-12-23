import type { AfterRefusal, StepRefusal } from "./history.js";
import { asSentence, type EditRefusal } from "./refused-edit.js";
import type { CommitReason, MutationIssue } from "./types/document.js";

/** Why an undo or redo step was refused, with what happens to the step because of it. */
export interface NotedIssue {
  readonly issue: MutationIssue;
  readonly undoNote?: string;
}

/** Whether an operation passes a limit that stays the same, so that it is refused every time. */
function is_too_large(issue: MutationIssue): boolean {
  return (
    issue.kind === "resource-limit" &&
    (issue.resource === "operations" ||
      issue.resource === "encoded-bytes" ||
      issue.resource === "batch-versions")
  );
}

export function stepRefusal(issue: MutationIssue): StepRefusal {
  const reason = issue.message;
  if (is_too_large(issue)) return { reason, nextTry: "never-works" };
  return { reason, nextTry: issue.kind === "invalid-operation" ? "may-work" : "can-work" };
}

export function notedIssue(issue: MutationIssue, after: AfterRefusal): NotedIssue {
  if (after === "kept") return { issue };

  const change =
    after === "given-up-with-steps-before" ? "This change and the ones before it" : "This change";
  return { issue, undoNote: `${change} can no longer be undone.` };
}

/** The issues as `mutation-rejected` and the result carry them. */
export function issuesForApp(refused: readonly NotedIssue[]): MutationIssue[] {
  return refused.map(({ issue, undoNote: note }) =>
    note === undefined ? issue : { ...issue, message: `${asSentence(issue.message)} ${note}` },
  );
}

export function refusalForUser(refused: readonly NotedIssue[], reason: CommitReason): EditRefusal {
  return {
    issues: refused.map(({ issue }) => issue),
    reason,
    undoNote: refused.find(({ undoNote: note }) => note !== undefined)?.undoNote,
  };
}
