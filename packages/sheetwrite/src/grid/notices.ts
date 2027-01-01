import type { GridState, Notice, Place, WatchedState } from "#grid/state";
import { TEXTS } from "#grid/texts";
import type { Problem } from "#workbook/types";

/** What the buttons of a notice do. */
export interface NoticeActions {
  isSameCell(place: Place): boolean;
  editAgain(noticeId: number): void;
  pasteOthers(noticeId: number): void;
}

interface ShownNotice {
  readonly message: string;
  readonly buttons: { readonly id: number; readonly label: string; readonly press: () => void }[];
}

/** What the grid has to tell, one below the other. It never takes the focus. */
export class Notices {
  readonly #element: HTMLElement;
  readonly #state: WatchedState<GridState>;
  readonly #actions: NoticeActions;
  #drawn = "";
  #lastId = 0;

  constructor(element: HTMLElement, state: WatchedState<GridState>, actions: NoticeActions) {
    this.#element = element;
    this.#state = state;
    this.#actions = actions;
    element.replaceChildren();
  }

  show(
    message: string,
    problems: readonly Problem[] = [],
    offer: Pick<Notice, "paste"> = {},
  ): void {
    // Below zero, so that it never is the id of a text.
    this.#lastId -= 1;
    const notice: Notice = { id: this.#lastId, message, problems, ...offer };
    this.#state.update(({ notices }) => ({ notices: [...notices, notice] }));
  }

  draw(): void {
    const { notices, draftProblems } = this.#state.current;
    const reasons = draftProblems.map(({ message }) => ({ message, buttons: [] }));
    const shown = [...reasons, ...notices.map((notice) => this.#shownOf(notice))];
    // Drawn anew only when it reads differently, so that a button stays under the pointer.
    const text = JSON.stringify(shown);
    if (text === this.#drawn) return;

    this.#drawn = text;
    this.#element.replaceChildren(
      ...shown.map(({ message, buttons }) => {
        const notice = element("p", message);
        for (const { label, press } of buttons) {
          const button = element("button", label);
          button.addEventListener("click", press);
          notice.append(button);
        }
        return notice;
      }),
    );
  }

  #shownOf({ id, message, draft, paste }: Notice): ShownNotice {
    const { editAgain, enterHere, pasteOthers, dismiss } = TEXTS.notices;
    const buttons: ShownNotice["buttons"] = [
      { id, label: dismiss, press: () => this.#dismiss(id) },
    ];
    if (paste) {
      buttons.unshift({ id, label: pasteOthers, press: () => this.#actions.pasteOthers(id) });
    }
    if (draft) {
      const label = this.#actions.isSameCell(draft) ? editAgain : enterHere;
      buttons.unshift({ id, label, press: () => this.#actions.editAgain(id) });
    }
    return { message, buttons };
  }

  #dismiss(wanted: number): void {
    this.#state.update(({ notices }) => ({ notices: notices.filter(({ id }) => id !== wanted) }));
  }
}

function element(tag: "p" | "button", text: string): HTMLElement {
  const made = document.createElement(tag);
  made.textContent = text;
  return made;
}
