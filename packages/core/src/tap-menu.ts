/** Gap, in milliseconds, within which a second tap makes a double tap. */
const DOUBLE_TAP_MS = 300;

/**
 * The touch route to a menu. iOS opens no context menu on a long press, so,
 * as Excel for iPad opens a cell's Edit menu on a tap, a tap on what is
 * already selected (the active cell, a selected chart) opens its menu. The
 * menu waits out the double-tap window, so a double tap still edits a cell,
 * and any new press in that window cancels it.
 */
export class TapMenu {
  private timer: number | undefined;
  /** When the last press began, to tell a double tap's second tap from a tap again. */
  private last_press = Number.NEGATIVE_INFINITY;
  private stop_watching: (() => void) | null = null;

  /**
   * Note one touch press. `open` runs once the press ends as a tap, within
   * `slop` pixels of where it started, that is not the second tap of a double
   * tap and that no new press follows. A press on something not selected yet
   * passes null: it only counts toward a double tap, and costs no listener.
   */
  press(down: PointerEvent, slop: number, open: (() => void) | null): void {
    this.follow(down, slop, open === null ? null : () => this.wait_then(open));
  }

  /**
   * Note a touch press whose tap runs `run` as soon as it ends, within the
   * tap's user activation, so `run` may open a window. A scroll, or the second
   * tap of a double tap, runs nothing.
   */
  tap(down: PointerEvent, slop: number, run: () => void): void {
    this.follow(down, slop, run);
  }

  private follow(down: PointerEvent, slop: number, on_tap: (() => void) | null): void {
    this.cancel();
    const is_second_tap = down.timeStamp - this.last_press < DOUBLE_TAP_MS;
    this.last_press = down.timeStamp;
    if (on_tap === null || is_second_tap) return;
    const end = (up: PointerEvent): void => {
      if (up.pointerId !== down.pointerId) return;
      this.cancel();
      const travel = Math.hypot(up.clientX - down.clientX, up.clientY - down.clientY);
      if (up.type === "pointerup" && travel <= slop) on_tap();
    };
    document.addEventListener("pointerup", end, true);
    document.addEventListener("pointercancel", end, true);
    this.stop_watching = () => {
      document.removeEventListener("pointerup", end, true);
      document.removeEventListener("pointercancel", end, true);
    };
  }

  /** Drop the press being followed and a menu still waiting to open. */
  cancel(): void {
    if (this.timer !== undefined) {
      window.clearTimeout(this.timer);
      this.timer = undefined;
    }
    if (this.stop_watching !== null) {
      this.stop_watching();
      this.stop_watching = null;
    }
  }

  private wait_then(open: () => void): void {
    // A press anywhere before the menu opens, such as a double tap's second
    // tap or the start of a scroll, means the tap was not a call for the menu.
    const on_press = (): void => this.cancel();
    document.addEventListener("pointerdown", on_press, true);
    this.stop_watching = () => document.removeEventListener("pointerdown", on_press, true);
    this.timer = window.setTimeout(() => {
      this.cancel();
      open();
    }, DOUBLE_TAP_MS);
  }
}
