import { POPUP_VIEWPORT_MARGIN } from "./menu-surface.js";
import type { CellAddress } from "./types/coordinates.js";
import type { Theme } from "./types/render.js";
import { seedWidgetTheme } from "./widget-theme.js";

/** How long the pointer rests on a noted cell before its note shows, as in Excel. */
export const NOTE_HOVER_DELAY_MS = 400;

/** Space between the cell edge and the card. */
const CARD_GAP = 4;

/** One cell in both coordinate spaces: view for geometry, data for the note. */
export interface NoteCell {
  readonly row: number;
  readonly col: number;
  readonly address: CellAddress;
}

/** Window (client) coordinates of a cell's box. */
interface NoteCellRect {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

interface NotePopoverDependencies {
  /** Grid root; the card mounts here so the widget theme variables reach it. */
  readonly host: HTMLElement;
  /** Element that receives pointer movement over the cells. */
  readonly scroller: HTMLElement;
  readonly theme: Theme;
  cellAt(clientX: number, clientY: number): NoteCell | null;
  noteAt(address: CellAddress): string | null;
  cellRect(cell: NoteCell): NoteCellRect;
  /** Accessible name of the editor for this cell. */
  editorLabel(cell: NoteCell): string;
  commit(address: CellAddress, text: string | null): void;
  /** Move focus back to the grid after a keyboard commit or cancel. */
  returnFocus(): void;
}

function same_cell(a: NoteCell | null, b: NoteCell): boolean {
  return (
    a !== null &&
    a.address.sheet === b.address.sheet &&
    a.address.row === b.address.row &&
    a.address.col === b.address.col
  );
}

/**
 * Excel-style cell notes: a read-only card that shows when the pointer rests
 * on a noted cell, and a text box that edits the focus cell's note. The card
 * never takes focus or pointer events, so the grid under it stays usable.
 */
export class NotePopover {
  private readonly card: HTMLDivElement;
  private readonly editor: HTMLTextAreaElement;
  private hover_timer: number | undefined;
  /**
   * Last cell under the pointer, with or without a note; null after the card
   * hides. A move inside this cell skips the note lookup, which scans every note.
   */
  private hovered: NoteCell | null = null;
  /** Cell whose note is open in the editor, with the text it had at open. */
  private editing: { readonly cell: NoteCell; readonly original: string | null } | null = null;

  constructor(private readonly deps: NotePopoverDependencies) {
    seedWidgetTheme(deps.host, deps.theme);

    // Position, visibility and hit-testing are behavior, so they stay inline;
    // everything cosmetic lives in styles.css.
    this.card = document.createElement("div");
    this.card.className = "sheetwrite-card sheetwrite-note";
    this.card.dataset.tone = "warning";
    this.card.setAttribute("role", "tooltip");
    this.card.style.position = "fixed";
    this.card.style.pointerEvents = "none";

    this.editor = document.createElement("textarea");
    this.editor.className = "sheetwrite-card sheetwrite-note-editor";
    this.editor.dataset.tone = "warning";
    this.editor.style.position = "fixed";
    this.editor.addEventListener("keydown", this.on_editor_key_down);
    this.editor.addEventListener("blur", this.on_editor_blur);

    deps.scroller.addEventListener("pointermove", this.on_pointer_move);
    deps.scroller.addEventListener("pointerleave", this.on_pointer_leave);
    deps.scroller.addEventListener("scroll", this.on_scroll, { passive: true });
  }

  /** Open the editor on `cell` with its current note, or empty for a new note. */
  edit(cell: NoteCell): void {
    this.hideCard();
    this.close_editor();

    const original = this.deps.noteAt(cell.address);
    this.editing = { cell, original };
    this.editor.value = original ?? "";
    this.editor.setAttribute("aria-label", this.deps.editorLabel(cell));
    this.deps.host.appendChild(this.editor);
    this.place(this.editor, cell);

    this.editor.focus();
    const end = this.editor.value.length;
    this.editor.setSelectionRange(end, end);
  }

  /** Follow the edited cell after a scroll, zoom or layout change. */
  reposition(): void {
    if (this.editing) this.place(this.editor, this.editing.cell);
  }

  /** Re-read the shown note after a note change; hide the card when it was removed. */
  refresh(): void {
    if (!this.card.isConnected || !this.hovered) return;

    const text = this.deps.noteAt(this.hovered.address);
    if (text === null) {
      this.hideCard();
      return;
    }

    this.card.textContent = text;
    this.place(this.card, this.hovered);
  }

  /** Hide the hover card; an open editor stays open. */
  hideCard(): void {
    window.clearTimeout(this.hover_timer);
    this.hover_timer = undefined;
    this.hovered = null;
    this.card.remove();
  }

  /** Hide the card and drop any unsaved editor text, e.g. on a sheet switch. */
  dismiss(): void {
    this.hideCard();
    this.close_editor();
  }

  destroy(): void {
    this.dismiss();
    this.editor.removeEventListener("keydown", this.on_editor_key_down);
    this.editor.removeEventListener("blur", this.on_editor_blur);
    this.deps.scroller.removeEventListener("pointermove", this.on_pointer_move);
    this.deps.scroller.removeEventListener("pointerleave", this.on_pointer_leave);
    this.deps.scroller.removeEventListener("scroll", this.on_scroll);
  }

  private show(cell: NoteCell): void {
    const text = this.deps.noteAt(cell.address);
    if (text === null) return;

    this.card.textContent = text;
    this.deps.host.appendChild(this.card);
    this.place(this.card, cell);
  }

  /**
   * Close the editor first, so the blur that removing a focused element can
   * fire finds no session and commits nothing.
   */
  private close_editor(): void {
    if (!this.editing) return;
    this.editing = null;
    this.editor.remove();
  }

  private commit(return_focus: boolean): void {
    const session = this.editing;
    if (!session) return;
    const value = this.editor.value;
    this.close_editor();

    // Blank text has nothing to show, so it removes the note.
    const text = value.trim() === "" ? null : value;
    if (text !== session.original) this.deps.commit(session.cell.address, text);
    if (return_focus) this.deps.returnFocus();
  }

  /**
   * Beside the cell's right edge, top-aligned. Flip to the left edge or up to
   * the cell's bottom when the window edge is near. The surface is fixed so
   * the host's `overflow: hidden` cannot clip it; a transformed ancestor moves
   * the fixed origin, so measure where (0, 0) lands and subtract it.
   */
  private place(surface: HTMLElement, cell: NoteCell): void {
    surface.style.left = "0px";
    surface.style.top = "0px";
    const origin = surface.getBoundingClientRect();
    const rect = this.deps.cellRect(cell);

    const right = rect.right + CARD_GAP;
    const fits_right = right + origin.width <= window.innerWidth - POPUP_VIEWPORT_MARGIN;
    const left = fits_right ? right : rect.left - CARD_GAP - origin.width;

    const fits_below = rect.top + origin.height <= window.innerHeight - POPUP_VIEWPORT_MARGIN;
    const top = fits_below ? rect.top : rect.bottom - origin.height;

    surface.style.left = `${Math.max(POPUP_VIEWPORT_MARGIN, left) - origin.left}px`;
    surface.style.top = `${Math.max(POPUP_VIEWPORT_MARGIN, top) - origin.top}px`;
  }

  private readonly on_pointer_move = (event: PointerEvent): void => {
    // Touch has no hover; a tap must not leave a card behind.
    if (event.pointerType === "touch") return;

    const cell = this.deps.cellAt(event.clientX, event.clientY);
    if (cell && same_cell(this.hovered, cell)) return;

    this.hideCard();
    this.hovered = cell;
    if (!cell || this.deps.noteAt(cell.address) === null) return;
    if (this.editing && same_cell(this.editing.cell, cell)) return;

    this.hover_timer = window.setTimeout(() => {
      this.hover_timer = undefined;
      this.show(cell);
    }, NOTE_HOVER_DELAY_MS);
  };

  private readonly on_pointer_leave = (): void => {
    this.hideCard();
  };

  private readonly on_scroll = (): void => {
    this.hideCard();
  };

  private readonly on_editor_key_down = (event: KeyboardEvent): void => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      this.close_editor();
      this.deps.returnFocus();
      return;
    }

    // Plain Enter types a new line, as in Excel; Ctrl or Cmd+Enter saves.
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      event.stopPropagation();
      this.commit(true);
    }
  };

  private readonly on_editor_blur = (): void => {
    this.commit(false);
  };
}
