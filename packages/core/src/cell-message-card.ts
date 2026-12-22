import { h } from "./dom.js";

const CARD_GAP = 4;

/** An input message is also the cell's description for screen readers (`aria-mirror.ts`); a refusal is only here. */
interface CellMessage {
  readonly kind: "input" | "refusal";
  readonly title: string;
  readonly text: string;
}

/** The card beside the active cell, below it unless it would leave the grid. */
export class CellMessageCard {
  private readonly card = h("div", { class: "sheetwrite-card sheetwrite-input-message" });

  constructor(private readonly parent: HTMLElement) {
    this.card.style.position = "absolute";
    this.card.style.pointerEvents = "none";
  }

  show(
    { kind, title, text }: CellMessage,
    cell: { x: number; y: number; w: number; h: number },
    bottom: number,
  ): void {
    const { card } = this;
    // An unchanged card is left alone, so a screen reader hears a refusal once.
    if (card.lastChild?.textContent !== text || card.firstChild?.textContent !== title) {
      card.ariaHidden = kind === "input" ? "true" : null;
      card.role = kind === "refusal" ? "alert" : null;
      card.replaceChildren(h("strong", { hidden: !title }, title), h("span", null, text));
    }
    if (!card.isConnected) this.parent.appendChild(card);
    const below = cell.y + cell.h + CARD_GAP;
    const above = cell.y - CARD_GAP - card.offsetHeight;
    card.style.left = `${Math.round(cell.x + cell.w / 2)}px`;
    card.style.top = `${Math.round(below + card.offsetHeight > bottom && above > 0 ? above : below)}px`;
  }

  hide(): void {
    this.card.remove();
  }
}
