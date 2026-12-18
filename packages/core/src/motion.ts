// Entry and exit motion of the chrome's popups, dialogs, panes and notices.
// The stylesheets draw it (primitives.css, "Motion"): a surface enters from
// --sheetwrite-motion-origin when it first shows, and leaves toward it while
// it carries data-leaving. Only opacity and transform move, for the duration
// tokens, which prefers-reduced-motion sets to 0 (tokens.css). This module
// places the origin and runs the exit; nothing here delays input: a leaving
// surface is inert from its first frame, and the caller hands focus on at once.

/** Surfaces that are leaving, with the timer that ends their exit. */
const leaving = new Map<HTMLElement, number>();

/** A point or a box the surface comes from: a button, a cell, a pointer. */
export interface MotionAnchor {
  readonly left: number;
  readonly top: number;
  readonly right?: number;
  readonly bottom?: number;
}

/**
 * Set where `surface` grows from and shrinks back to: the point of `anchor`'s
 * middle nearest the surface, in the surface's own box at viewport position
 * `box`. A menu under its button grows down from it, one flipped above grows
 * up, and a submenu grows out of its row. A surface built with
 * `data-motion="grow"` moves on its first show too; one marked here moves
 * from its next.
 */
export function setMotionOrigin(
  surface: HTMLElement,
  anchor: MotionAnchor,
  box: {
    readonly left: number;
    readonly top: number;
    readonly width: number;
    readonly height: number;
  },
): void {
  const middle_x = (anchor.left + (anchor.right ?? anchor.left)) / 2;
  const middle_y = (anchor.top + (anchor.bottom ?? anchor.top)) / 2;
  const x = Math.min(Math.max(middle_x - box.left, 0), box.width);
  const y = Math.min(Math.max(middle_y - box.top, 0), box.height);
  surface.dataset.motion = "grow";
  surface.style.setProperty("--sheetwrite-motion-origin", `${Math.round(x)}px ${Math.round(y)}px`);
}

/** Milliseconds of `surface`'s exit: the fast duration token where it is (0 under reduced motion). */
function exit_ms(surface: HTMLElement): number {
  const value = getComputedStyle(surface).getPropertyValue("--sheetwrite-duration-fast").trim();
  const amount = Number.parseFloat(value);
  if (!Number.isFinite(amount)) return 0;
  return value.endsWith("ms") ? amount : amount * 1000;
}

/**
 * Take `surface` out: it turns inert at once, plays its exit, and then `hide`
 * runs (remove it, or set it hidden). Under reduced motion, or for a surface
 * not on screen, `hide` runs now. A surface that shows again before its exit
 * ends takes `stay`.
 */
export function leave(surface: HTMLElement, hide: () => void): void {
  stay(surface);
  const ms = surface.isConnected ? exit_ms(surface) : 0;
  if (ms === 0) {
    hide();
    return;
  }
  surface.inert = true;
  surface.dataset.leaving = "";
  leaving.set(
    surface,
    window.setTimeout(() => {
      leaving.delete(surface);
      hide();
      surface.inert = false;
      delete surface.dataset.leaving;
    }, ms),
  );
}

/**
 * Keep `surface` when it shows again while it leaves: its exit stops and it
 * turns back from where it got to, so a menu opened twice in a row never
 * blinks.
 */
export function stay(surface: HTMLElement): void {
  const timer = leaving.get(surface);
  if (timer === undefined) return;
  window.clearTimeout(timer);
  leaving.delete(surface);
  surface.inert = false;
  delete surface.dataset.leaving;
}
