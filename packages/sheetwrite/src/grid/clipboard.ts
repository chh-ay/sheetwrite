import { packCellBlock } from "@sheetwrite/wasm";

import { cellOnSheet } from "#grid/address";
import { answerOf } from "#grid/commands";
import type { Editor } from "#grid/editor";
import type { Notices } from "#grid/notices";
import type { GridState, Notice, WatchedState } from "#grid/state";
import { TEXTS } from "#grid/texts";
import type { EditOptions } from "#workbook/types";
import type { Workbook } from "#workbook/workbook";

import { cellsOfText } from "./clipboard/cells-of-text.js";

export type { TextBlock } from "./clipboard/cells-of-text.js";

/** Kinds in a packed block. */
const KIND_BLANK = 0;
const KIND_TEXT = 2;

export class Clipboard {
  readonly #state: WatchedState<GridState>;
  readonly #workbook: Workbook;
  readonly #notices: Notices;
  readonly #editor: Editor;

  constructor(
    state: WatchedState<GridState>,
    workbook: Workbook,
    notices: Notices,
    editor: Editor,
  ) {
    this.#state = state;
    this.#workbook = workbook;
    this.#notices = notices;
    this.#editor = editor;
  }

  /** Reads the event and not `navigator.clipboard`, which would ask the person for a permission. */
  paste(event: ClipboardEvent): void {
    if (this.#editor.openDraft) return;

    event.preventDefault();
    const block = cellsOfText(event.clipboardData?.getData("text/plain") ?? "");
    if (!block) return this.#notices.show(TEXTS.notices.pasteTooLarge);
    if (block.texts.length === 0) return;

    const { nextCell, sheetId, activeCell } = this.#state.current;
    const { revision } = this.#workbook;
    const paste = { sheetId, cell: nextCell ?? activeCell, revision, block };
    this.#editor.inOrder(
      () => void this.#write(paste, {}),
      () => this.#notices.show(TEXTS.notices.notPasted),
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
    const { status, problems } = await answerOf(
      this.#workbook.editPlaces(
        revision,
        {
          action: "writeCells",
          target: cellOnSheet(sheet, cell),
          values: { block: 0 },
          parseTexts: true,
        },
        options,
        [packed],
      ),
    );
    if (problems.length === 0) return;

    const message = problems.map((problem) => problem.message).join(" ");
    const isLocked = status === "refused" && problems.every(({ code }) => code === "protected");
    this.#notices.show(message, problems, isLocked ? { paste } : {});
  }
}
