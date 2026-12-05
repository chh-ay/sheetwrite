// The one keyboard model of menus, lists, tab rows and toolbars: which item an
// arrow, Home, End or Page key moves to. It is a module of its own, with no
// imports, because bundlers that copy small shared modules into each chunk
// (webpack) copy it into every dialog and list that moves by keys.

/** How {@link listStep} moves. */
export interface ListMoves {
  /** Past either end to the other, as a menu does; else it stops there, as a list does. */
  readonly wrap: boolean;
  /**
   * The arrows that move: Down and Up for a list or menu (the default), Right
   * and Left for a row of tabs or buttons, or both for a surface of either.
   */
  readonly orientation?: "vertical" | "horizontal" | "both";
  /** How far Page Down and Page Up move; without it they move nothing. */
  readonly page?: number;
  /**
   * Whether an item can take the move. A move lands on the nearest such
   * item, searching on in the arrow's direction, or back toward the current
   * item for Home, End and a page; it stays put when there is none.
   */
  readonly enabled?: (index: number) => boolean;
}

/**
 * The item a key moves to among `count` items from `current` (-1 when none
 * is current): an arrow of the orientation moves by one, Page Down and Page
 * Up by a page, Home and End to the ends. From no item, a move forward
 * starts at the first and a move back at the last. Null when the key moves
 * nothing.
 */
export function listStep(
  key: string,
  current: number,
  count: number,
  moves: ListMoves,
): number | null {
  if (count === 0) return null;
  const vertical = moves.orientation !== "horizontal";
  const horizontal = moves.orientation === "horizontal" || moves.orientation === "both";
  const forward = (vertical && key === "ArrowDown") || (horizontal && key === "ArrowRight");
  const back = (vertical && key === "ArrowUp") || (horizontal && key === "ArrowLeft");
  const page =
    moves.page !== undefined && (key === "PageDown" || key === "PageUp") ? moves.page : 0;
  let target: number;
  if (key === "Home") target = 0;
  else if (key === "End") target = count - 1;
  else if (!forward && !back && page === 0) return null;
  else if (current < 0) target = forward || key === "PageDown" ? 0 : count - 1;
  else {
    const next = current + (forward ? 1 : back ? -1 : key === "PageDown" ? page : -page);
    target = moves.wrap ? (next + count) % count : Math.max(0, Math.min(count - 1, next));
  }
  const enabled = moves.enabled;
  if (enabled === undefined) return target;
  const toward = forward || key === "Home" || key === "PageUp" ? 1 : -1;
  for (let at = target; at >= 0 && at < count; at += toward) if (enabled(at)) return at;
  return current;
}
