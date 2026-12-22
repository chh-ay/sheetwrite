// A list that floats under the control it opens from: the dropdown's and the
// name box's. It is fixed over its host, so a scrolling panel cannot clip it.

import { fitPopup, type PopupPlacement, popupPosition } from "./menu-surface.js";
import { setMotionOrigin, stay } from "./motion.js";

/** The list opens under its field, as a native select's does. */
const PLACEMENT: PopupPlacement = { side: "below", gap: 2 };

/**
 * Shows `surface` in `host` under `anchor`, flipped above or narrowed to stay
 * on screen. Calls `dismiss` on a press outside both, when the window resizes
 * and when a scroll carries the anchor away, as Excel's lists close. Aborting
 * the returned controller stops that; the caller removes the surface.
 */
export function floatUnder(
  anchor: HTMLElement,
  surface: HTMLElement,
  host: HTMLElement,
  dismiss: () => void,
): AbortController {
  stay(surface);
  host.appendChild(surface);

  // A transformed or contained host moves "fixed" (0, 0), so measure where it
  // lands and subtract it, as `RibbonPopup.place` does.
  const placed = anchor.getBoundingClientRect();
  surface.style.minWidth = `${placed.width}px`;
  surface.style.left = "0px";
  surface.style.top = "0px";

  const origin = fitPopup(surface, placed, PLACEMENT);
  const { left, top } = popupPosition(placed, origin, PLACEMENT);
  surface.style.left = `${left - origin.left}px`;
  surface.style.top = `${top - origin.top}px`;
  setMotionOrigin(surface, placed, surface.getBoundingClientRect());

  const listening = new AbortController();
  const { signal } = listening;
  document.addEventListener(
    "pointerdown",
    ({ target }) => {
      if (target instanceof Node && (anchor.contains(target) || surface.contains(target))) return;
      dismiss();
    },
    { capture: true, signal },
  );

  document.addEventListener(
    "scroll",
    (event) => {
      if (event.target === surface) return;
      const rect = anchor.getBoundingClientRect();
      const is_moved =
        Math.abs(rect.left - placed.left) >= 0.5 || Math.abs(rect.top - placed.top) >= 0.5;
      if (is_moved) dismiss();
    },
    { capture: true, signal },
  );

  window.addEventListener("resize", dismiss, { signal });
  return listening;
}
