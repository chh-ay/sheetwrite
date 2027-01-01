import { packCellBlock } from "@sheetwrite/wasm";

import { cellName, onSheet } from "#grid/address";
import type { Editor } from "#grid/editor";
import { type Edits, problemsOfSelection } from "#grid/edits";
import type { Notices } from "#grid/notices";
import { KIND_BLANK, KIND_TEXT } from "#grid/paint/shown-cells";
import { activeAreaOf, cellArea, withWholeLines } from "#grid/selection";
import { type GridState, type Notice, typingIn, type WatchedState } from "#grid/state";
import { TEXTS } from "#grid/texts";
import type { EditOptions } from "#workbook/types";
import type { Workbook } from "#workbook/workbook";

import { cellsOfText } from "./clipboard/cells-of-text.js";

export type { TextBlock } from "./clipboard/cells-of-text.js";

export class Clipboard {
  readonly #state: WatchedState<GridState>;
  readonly #workbook: Workbook;
  readonly #edits: Edits;
  readonly #notices: Notices;
  readonly #editor: Editor;

  constructor(
    state: WatchedState<GridState>,
    workbook: Workbook,
    edits: Edits,
    notices: Notices,
    editor: Editor,
  ) {
    this.#state = state;
    this.#workbook = workbook;
    this.#edits = edits;
    this.#notices = notices;
    this.#editor = editor;
  }

  /** Reads the event and not `navigator.clipboard`, which would ask the person for a permission. */
  paste(event: ClipboardEvent): void {
    if (this.#editor.openDraft) return;

    event.preventDefault();
    const block = cellsOfText(event.clipboardData?.getData("text/plain") ?? "");
    if (!block) {
      return this.#notices.add({ message: TEXTS.notices.pasteTooLarge, problems: [] });
    }
    if (block.texts.length === 0) return;

    const { sheetId } = this.#state.current;
    const { selection } = typingIn(this.#state.current);
    const area = activeAreaOf(selection);
    const { first } = withWholeLines(area, this.#workbook.sheetWithId(sheetId));
    const paste = { sheetId, cell: first, revision: selection.chosenAt, block };
    this.#editor.inOrder(
      () => void this.#write(paste, {}),
      () => this.#notices.add({ message: TEXTS.notices.notPasted, problems: [] }),
    );
  }

  /** Fills the cells that aren't locked, in the place where the paste was refused. */
  async pasteOthers(noticeId: number): Promise<void> {
    const { notices } = this.#state.current;
    const paste = notices.find(({ id }) => id === noticeId)?.paste;
    if (!paste) return;

    this.#state.update(() => ({ notices: notices.filter(({ id }) => id !== noticeId) }));
    await this.#write(paste, { onRefusedCell: "skip" });
  }

  async #write(paste: NonNullable<Notice["paste"]>, options: EditOptions): Promise<void> {
    const { sheetId, cell, revision, block } = paste;
    const sheet = this.#workbook.sheetWithId(sheetId);
    const packed = packCellBlock({
      ...block,
      kinds: Uint8Array.from(block.texts, (text) => (text === "" ? KIND_BLANK : KIND_TEXT)),
    });
    const chosen = this.#editor.chosen(sheetId, [cellArea(cell)], revision);
    const asked = this.#workbook.editChosen(
      chosen,
      () => [
        {
          action: "writeCells",
          target: onSheet(sheet, cellName(cell)),
          values: { block: 0 },
          parseTexts: true,
        },
      ],
      options,
      [packed],
    );
    await this.#edits.make(asked, (result) => {
      const told = problemsOfSelection(result, !chosen.areSame());
      const isLocked =
        result.status === "refused" && result.problems.every(({ code }) => code === "protected");
      return told && isLocked ? { ...told, paste } : told;
    });
  }
}
