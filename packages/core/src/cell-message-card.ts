import { h } from "./dom.js";
import { popupPosition } from "./menu-surface.js";

const CARD_GAP = 4;

/** An input message is also the cell's description for screen readers (`aria-mirror.ts`); a refusal is only here. */
interface CellMessage {
  readonly kind: "input" | "refusal";
  readonly title: string;
  readonly text: string;
}

/** The card at the active cell, below it unless it would leave the grid. */
export class CellMessageCard {
  private readonly card = h("div", { class: "sheetwrite-card sheetwrite-input-message" });

  constructor(private readonly parent: HTMLElement) {
    this.card.style.position = "absolute";
    this.card.style.pointerEvents = "none";
  }

  show(
    { kind, title, text }: CellMessage,
    cell: { x: number; y: number; w: number; h: number },
    room: { width: number; height: number },
  ): void {
    const { card } = this;
    // An unchanged card is left alone, so a screen reader hears a refusal once.
    if (card.lastChild?.textContent !== text || card.firstChild?.textContent !== title) {
      card.ariaHidden = kind === "input" ? "true" : null;
      card.role = kind === "refusal" ? "alert" : null;
      card.replaceChildren(h("strong", { hidden: !title }, title), h("span", null, text));
    }
    if (!card.isConnected) this.parent.appendChild(card);
    const { left, top } = popupPosition(
      { left: cell.x + cell.w / 2, top: cell.y, bottom: cell.y + cell.h },
      { width: card.offsetWidth, height: card.offsetHeight },
      { side: "below", gap: CARD_GAP },
      { left: 0, top: 0, right: room.width, bottom: room.height },
    );
    card.style.left = `${Math.round(left)}px`;
    card.style.top = `${Math.round(top)}px`;
  }

  hide(): void {
    this.card.remove();
  }
}
