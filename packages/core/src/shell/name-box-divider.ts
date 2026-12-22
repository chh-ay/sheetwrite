// Excel's three dots between the name box and the formula bar, which change
// the name box's width.

import type { Scope } from "../scope.js";
import { type SplitterWidth, splitter } from "../splitter.js";

/** Room for a reference such as AA1000 beside the arrow, in CSS pixels. */
const MIN_WIDTH = 80;
/** Past this only the longest names gain, and the formula loses its room. */
const MAX_WIDTH = 400;

/** The width the user chose last, for name boxes made later on the page. */
let chosen_width: number | null = null;

let divider_serial = 0;

/** The width of `box` in its row. shell.css holds it to half of the row, also when the row narrows. */
class NameBoxWidth implements SplitterWidth {
  readonly min = MIN_WIDTH;

  constructor(private readonly box: HTMLElement) {}

  get max(): number {
    const row_width = this.box.parentElement?.clientWidth ?? 0;
    if (row_width === 0) return MAX_WIDTH;
    return Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, Math.floor(row_width / 2)));
  }

  get value(): number {
    return this.box.offsetWidth;
  }

  set(width: number): void {
    chosen_width = Math.min(Math.max(Math.round(width), MIN_WIDTH), this.max);
    this.show(chosen_width);
  }

  show(width: number): void {
    this.box.style.setProperty("--sheetwrite-name-box-width", `${width}px`);
  }
}

/** The divider for `box`, which takes the width the user chose before. `lifetime` is the box's. */
export function nameBoxDivider(box: HTMLElement, lifetime: Scope): HTMLElement {
  box.id = `sheetwrite-name-box-${++divider_serial}`;
  const width = new NameBoxWidth(box);
  if (chosen_width !== null) width.show(chosen_width);

  const { handle, update } = splitter({
    className: "sheetwrite-name-box-divider",
    label: "Resize Name Box",
    controls: box.id,
    width,
    direction: () => (getComputedStyle(box).direction === "rtl" ? -1 : 1),
  });

  // A screen reader can reach the divider without the focus, and before the
  // box is in the page it has no width to tell.
  if (typeof ResizeObserver === "function") {
    const resized = new ResizeObserver(update);
    resized.observe(box);
    lifetime.add(() => resized.disconnect());
  }

  // The row can have changed since, which moves the widest width.
  handle.addEventListener("focus", update);
  return handle;
}
