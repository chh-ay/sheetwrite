import {
  fitPopup,
  POPUP_VIEWPORT_MARGIN,
  type PopupPlacement,
  popupPosition,
} from "./menu-surface.js";
import type { CellAddress } from "./types/coordinates.js";
import type { CellNote } from "./types/document.js";
import type { Theme } from "./types/render.js";
import { seedWidgetTheme } from "./widget-theme.js";

/** How long the pointer rests on a noted cell before its note shows, as in Excel. */
export const NOTE_HOVER_DELAY_MS = 400;

/** Space between the cell edge and the card. */
const CARD_GAP = 4;

/** A note with no room beside its cell (a phone) goes under it, or over it near the bottom. */
const UNDER_CELL: PopupPlacement = { side: "below", gap: CARD_GAP };

/** One cell in both coordinate spaces: view for geometry, data for the note. */
export interface NoteCell {
  readonly row: number;
  readonly col: number;
  readonly address: CellAddress;
}

/** A noted cell and its note's text. */
export interface NotedCell {
  readonly cell: NoteCell;
  readonly text: string;
}

/** Window (client) coordinates of a box: a cell, or the area a note stays inside. */
interface ClientBox {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

export interface NotePopoverDependencies {
  /** Grid root; the card mounts here so the widget theme variables reach it. */
  readonly host: HTMLElement;
  /** Element that receives pointer movement over the cells. */
  readonly scroller: HTMLElement;
  readonly theme: Theme;
  cellAt(clientX: number, clientY: number): NoteCell | null;
  noteAt(address: CellAddress): CellNote | null;
  cellRect(cell: NoteCell): ClientBox;
  /**
   * The active sheet's shown notes (`CellNote.visible`), or with `all` every
   * note, on rows and columns that show, in no particular order.
   */
  shownNotes(all: boolean): readonly NotedCell[];
  /** The cell area in window coordinates, headers left out: where shown notes stay. */
  cellsRect(): ClientBox;
  /** Whether the active sheet shows right to left, so notes open on the cells' left. */
  rightToLeft(): boolean;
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
 * Where a note of `size` goes beside its cell, as Excel puts it: on the
 * cell's far side from column A, right of it or, on a right-to-left sheet,
 * left of it, and top-aligned; on the other side when the far side has no
 * room, moved up so it ends inside `bounds`. Null when neither side has room.
 */
function beside_cell(
  cell: ClientBox,
  size: { readonly width: number; readonly height: number },
  bounds: ClientBox,
  right_to_left: boolean,
): { left: number; top: number } | null {
  const right_side = cell.right + CARD_GAP;
  const left_side = cell.left - CARD_GAP - size.width;
  const right_fits = right_side + size.width <= bounds.right;
  const left_fits = left_side >= bounds.left;
  let left: number;
  if (right_fits && !(right_to_left && left_fits)) left = right_side;
  else if (left_fits) left = left_side;
  else return null;

  const top = Math.max(bounds.top, Math.min(cell.top, bounds.bottom - size.height));
  return { left, top };
}

/**
 * A shown note with no room beside its cell: under it, or over it when the
 * cell ends near the bottom of `bounds`, kept inside them across.
 */
function under_cell(
  cell: ClientBox,
  size: { readonly width: number; readonly height: number },
  bounds: ClientBox,
  right_to_left: boolean,
): { left: number; top: number } {
  const below = cell.bottom + CARD_GAP;
  const top = below + size.height <= bounds.bottom ? below : cell.top - CARD_GAP - size.height;
  // Lined up with the cell's edge on column A's side.
  const start = right_to_left ? cell.right - size.width : cell.left;
  const left = Math.max(bounds.left, Math.min(start, bounds.right - size.width));
  return { left, top };
}

/**
 * Excel-style cell notes: a read-only card that shows when the pointer rests
 * on a noted cell, a text box that edits the focus cell's note, and the notes
 * kept on screen: those shown with Show/Hide Note (`CellNote.visible`, saved
 * in the workbook), or all of them with Show All Notes. Cards never take
 * focus or pointer events, so the grid under them stays usable.
 */
export class NotePopover {
  private readonly card: HTMLDivElement;
  private readonly editor: HTMLTextAreaElement;
  /** Holds the shown notes; it covers the host, so they scroll with the page. */
  private readonly shown_layer: HTMLDivElement;
  private readonly shown_cards: HTMLDivElement[] = [];
  private hover_timer: number | undefined;
  /**
   * Last cell under the pointer, with or without a note; null after the card
   * hides. A move inside this cell skips the note lookup, which scans every note.
   */
  private hovered: NoteCell | null = null;
  /** Cell whose note is open in the editor, with the text it had at open. */
  private editing: { readonly cell: NoteCell; readonly original: string | null } | null = null;
  /** Show All Notes: every note on screen, on every sheet, for the session. */
  private all_shown = false;
  private closed = false;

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

    this.shown_layer = document.createElement("div");
    this.shown_layer.className = "sheetwrite-notes-shown";
    this.shown_layer.style.position = "absolute";
    this.shown_layer.style.inset = "0";
    this.shown_layer.style.pointerEvents = "none";

    deps.scroller.addEventListener("pointermove", this.on_pointer_move);
    deps.scroller.addEventListener("pointerleave", this.on_pointer_leave);
    deps.scroller.addEventListener("scroll", this.on_scroll, { passive: true });
  }

  /** Open the editor on `cell` with its current note, or empty for a new note. */
  edit(cell: NoteCell): void {
    this.hideCard();
    this.close_editor();

    const original = this.deps.noteAt(cell.address)?.text ?? null;
    this.editing = { cell, original };
    this.editor.value = original ?? "";
    this.editor.setAttribute("aria-label", this.deps.editorLabel(cell));
    this.deps.host.appendChild(this.editor);
    this.place(this.editor, cell);
    // The editor takes the place of the cell's shown note.
    this.render_shown();

    this.editor.focus();
    const end = this.editor.value.length;
    this.editor.setSelectionRange(end, end);
  }

  /** Show `cell`'s note in the card until the pointer moves on or the grid scrolls. */
  showCard(cell: NoteCell): void {
    this.hideCard();
    this.hovered = cell;
    this.show(cell);
  }

  get allShown(): boolean {
    return this.all_shown;
  }

  /** Show All Notes: show every note, or only those shown with Show/Hide Note. */
  toggleAllShown(): void {
    this.all_shown = !this.all_shown;
    this.hideCard();
    this.render_shown();
  }

  /** Follow the cells after a scroll, zoom or layout change. */
  reposition(): void {
    if (this.editing) this.place(this.editor, this.editing.cell);
    this.render_shown();
  }

  /**
   * Re-read the notes after a note change: redraw the shown notes, and update
   * the hover card, which hides when its note was removed or is now shown.
   */
  refresh(): void {
    this.render_shown();
    if (!this.card.isConnected || !this.hovered) return;

    const note = this.deps.noteAt(this.hovered.address);
    if (note === null || note.visible === true) {
      this.hideCard();
      return;
    }

    this.card.textContent = note.text;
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
    // Closing the editor redraws the shown notes; a grid being torn down has
    // no geometry to read for them.
    this.closed = true;
    this.shown_cards.length = 0;
    this.shown_layer.remove();
    this.dismiss();
    this.editor.removeEventListener("keydown", this.on_editor_key_down);
    this.editor.removeEventListener("blur", this.on_editor_blur);
    this.deps.scroller.removeEventListener("pointermove", this.on_pointer_move);
    this.deps.scroller.removeEventListener("pointerleave", this.on_pointer_leave);
    this.deps.scroller.removeEventListener("scroll", this.on_scroll);
  }

  private show(cell: NoteCell): void {
    const note = this.deps.noteAt(cell.address);
    if (note === null) return;

    this.card.textContent = note.text;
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
    this.render_shown();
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
   * Beside the cell, inside the window (`beside_cell`). Where neither side
   * has room, as on a phone, under the cell, or over it near the window's
   * bottom, so the note never covers its own cell. The surface is fixed so
   * the host's `overflow: hidden` cannot clip it; a transformed ancestor moves
   * the fixed origin, so measure where (0, 0) lands and subtract it.
   */
  private place(surface: HTMLElement, cell: NoteCell): void {
    surface.style.left = "0px";
    surface.style.top = "0px";
    surface.style.maxWidth = "";
    surface.style.maxHeight = "";
    const origin = surface.getBoundingClientRect();
    const rect = this.deps.cellRect(cell);
    const { clientWidth: window_width, clientHeight: window_height } = document.documentElement;
    const window_box = {
      left: POPUP_VIEWPORT_MARGIN,
      top: POPUP_VIEWPORT_MARGIN,
      right: window_width - POPUP_VIEWPORT_MARGIN,
      bottom: window_height - POPUP_VIEWPORT_MARGIN,
    };

    const position =
      beside_cell(rect, origin, window_box, this.deps.rightToLeft()) ??
      popupPosition(rect, fitPopup(surface, rect, UNDER_CELL), UNDER_CELL);
    surface.style.left = `${position.left - origin.left}px`;
    surface.style.top = `${position.top - origin.top}px`;
  }

  /**
   * Draw the notes kept on screen whose cells show, each beside its cell
   * inside the cell area. Cards are reused; text is written, then every card
   * measured, then placed, so the layout is read once.
   */
  private render_shown(): void {
    if (this.closed) return;

    const shown = this.deps.shownNotes(this.all_shown);
    if (shown.length === 0 && this.shown_cards.length === 0) return;

    const bounds = this.deps.cellsRect();
    const notes = this.on_screen(shown, bounds);
    for (const [index, note] of notes.entries()) {
      const card = this.shown_cards[index] ?? this.add_shown_card();
      if (card.textContent !== note.text) card.textContent = note.text;
      // An absolute box near the layer's edge shrinks, so measure each at the origin.
      card.style.left = "0px";
      card.style.top = "0px";
    }
    for (const card of this.shown_cards.splice(notes.length)) card.remove();
    if (notes.length === 0) {
      this.shown_layer.remove();
      return;
    }

    if (!this.shown_layer.isConnected) this.deps.host.appendChild(this.shown_layer);
    const layer = this.shown_layer.getBoundingClientRect();
    const sizes = this.shown_cards.map((card) => card.getBoundingClientRect());
    for (const [index, note] of notes.entries()) {
      const card = this.shown_cards[index];
      const size = sizes[index];
      if (!card || !size) continue;

      const rect = this.deps.cellRect(note.cell);
      const right_to_left = this.deps.rightToLeft();
      const position =
        beside_cell(rect, size, bounds, right_to_left) ??
        under_cell(rect, size, bounds, right_to_left);
      card.style.left = `${position.left - layer.left}px`;
      card.style.top = `${position.top - layer.top}px`;
    }
  }

  /** The `notes` whose cells are in `bounds`, the one being edited left out. */
  private on_screen(notes: readonly NotedCell[], bounds: ClientBox): NotedCell[] {
    return notes.filter(({ cell }) => {
      if (this.editing && same_cell(this.editing.cell, cell)) return false;

      const rect = this.deps.cellRect(cell);
      return (
        rect.left < bounds.right &&
        bounds.left < rect.right &&
        rect.top < bounds.bottom &&
        bounds.top < rect.bottom
      );
    });
  }

  private add_shown_card(): HTMLDivElement {
    const card = document.createElement("div");
    card.className = "sheetwrite-card sheetwrite-note";
    card.dataset.tone = "warning";
    card.dataset.shown = "";
    card.style.position = "absolute";
    this.shown_layer.appendChild(card);
    this.shown_cards.push(card);
    return card;
  }

  private readonly on_pointer_move = (event: PointerEvent): void => {
    // Touch has no hover; a tap must not leave a card behind.
    if (event.pointerType === "touch") return;

    const cell = this.deps.cellAt(event.clientX, event.clientY);
    if (cell && same_cell(this.hovered, cell)) return;

    this.hideCard();
    this.hovered = cell;
    const note = cell ? this.deps.noteAt(cell.address) : null;
    if (!cell || note === null) return;
    if (this.editing && same_cell(this.editing.cell, cell)) return;
    // A note already on screen needs no second card.
    if (this.all_shown || note.visible === true) return;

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
