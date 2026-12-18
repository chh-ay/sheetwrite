import { h } from "./dom.js";
import type { IconName } from "./icons/icon-names.js";
import { iconNode } from "./icons/resolve.js";
import { leave } from "./motion.js";
import type { Scope } from "./scope.js";
import type { Grid, IconOverrides } from "./types/grid.js";
import type {
  Notice,
  NoticeKind,
  NoticeOptions,
  ProgressOptions,
  ProgressTask,
} from "./types/notice.js";

/** How long a notice stays by kind, in milliseconds; one with an action stays at least as long as a warning. */
const NOTICE_MS: Record<NoticeKind, number> = {
  info: 5000,
  success: 5000,
  warning: 8000,
  error: 10_000,
};

/** At most this many notices show; older ones wait for a place. */
const MAX_SHOWN = 3;

/** Notices kept waiting beyond the shown ones; older ones than these are dropped. */
const MAX_WAITING = 20;

/** A grid narrower than this lays its notices across its width. */
const NARROW_WIDTH = 600;

/** Progress shows only for work that lasts longer than this, so fast work never flashes. */
const PROGRESS_DELAY_MS = 400;

/** Once shown, progress stays at least this long, so it does not blink away. */
const PROGRESS_MIN_MS = 600;

const ICONS: Record<NoticeKind, IconName> = {
  info: "noticeInfo",
  success: "noticeSuccess",
  warning: "noticeWarning",
  error: "noticeError",
};

/** What the notices of one grid read from it. */
export interface NoticeHost {
  /** The grid's element; notices are laid over its cells. */
  readonly host: HTMLElement;
  readonly lifetime: Scope;
  readonly icons: () => IconOverrides | undefined;
  /** The active cell, or null without one. */
  readonly activeCell: () => { readonly row: number; readonly col: number } | null;
  /** A cell's box in client coordinates. */
  readonly cellRect: (
    row: number,
    col: number,
  ) => { readonly top: number; readonly bottom: number };
  /** The height of the column headers, under which notices and the progress pill sit. */
  readonly headerHeight: () => number;
  /** The height of the grid's own sheet tabs at its bottom, above which notices sit. */
  readonly bottomInset: () => number;
}

interface ShownNotice {
  readonly element: HTMLElement;
  readonly options: NoticeOptions;
}

interface RunningTask {
  options: ProgressOptions;
}

/**
 * Where progress shows: `element` is what is placed, `bar` the element with
 * the progressbar role, which is the whole status-bar form, and the pill's
 * bottom edge.
 */
interface ProgressView {
  readonly element: HTMLElement;
  readonly bar: HTMLElement;
  readonly label: HTMLElement;
  /** The pill's Cancel; the status-bar form has none, as Excel's status bar has none. */
  readonly cancel: HTMLButtonElement | null;
}

/** Whether two vertical spans overlap. */
function overlaps(
  a: { readonly top: number; readonly bottom: number },
  b: { readonly top: number; readonly bottom: number },
): boolean {
  return a.bottom > b.top && a.top < b.bottom;
}

/**
 * The notices of one grid: outcome cards stacked at the bottom of its cells,
 * and progress for long work, announced to screen readers through two live
 * regions that exist before any text arrives, so every message is read once.
 */
export class NoticeCenter {
  private readonly stack: HTMLElement;
  private readonly polite: HTMLElement;
  private readonly assertive: HTMLElement;
  private readonly shown: ShownNotice[] = [];
  /** Older notices that wait for a place, oldest first; they show again as shown ones go. */
  private readonly waiting: ShownNotice[] = [];
  private readonly tasks: RunningTask[] = [];
  /** The shell's status bar, which a shell lends; null shows the pill. */
  private status_slot: HTMLElement | null = null;
  private progress_view: ProgressView | null = null;
  private progress_timer: number | undefined;
  /** The minimum-time removal of the progress, which destroy cancels. */
  private progress_removal: number | undefined;
  /** Announcements waiting for their frame; destroy cancels them. */
  private readonly frames = new Set<number>();
  /** Set once the delay passed for the running work, until it ends. */
  private progress_visible = false;
  private progress_shown_at = 0;

  constructor(private readonly options: NoticeHost) {
    this.stack = h("section", {
      class: "sheetwrite-notices",
      "aria-label": "Notifications",
      hidden: true,
    });
    this.polite = h("div", { class: "sheetwrite-notices-live", role: "status" });
    this.assertive = h("div", { class: "sheetwrite-notices-live", role: "alert" });
    this.stack.addEventListener("keydown", (event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      const target = event.target;
      const notice = this.shown.find(
        (entry) => target instanceof Node && entry.element.contains(target),
      );
      if (notice) this.dismiss(notice);
      this.focus_grid();
    });
    options.host.append(this.stack, this.polite, this.assertive);
    options.lifetime.add(() => this.destroy());
  }

  /** The stack, which F6 reaches while it shows notices; null while none shows. */
  get region(): HTMLElement | null {
    return this.stack.hidden ? null : this.stack;
  }

  notify(options: NoticeOptions): Notice {
    if (this.options.lifetime.closed) return { dismiss: () => {} };
    const entry: ShownNotice = { element: this.card(options), options };
    if (this.shown.length >= MAX_SHOWN) this.park_oldest();
    this.show(entry);

    return { dismiss: () => this.dismiss(entry) };
  }

  progress(options: ProgressOptions): ProgressTask {
    const task: RunningTask = { options };
    this.tasks.push(task);
    this.schedule_progress();

    return {
      update: (changes) => {
        task.options = { ...task.options, ...changes };
        this.render_progress();
      },
      done: (outcome) => {
        const index = this.tasks.indexOf(task);
        if (index === -1) return;
        this.tasks.splice(index, 1);
        this.finish_progress(task);
        if (outcome) this.notify(outcome);
      },
    };
  }

  /** A shell lends its status bar, where progress shows as Excel's status bar shows it. */
  setStatusSlot(slot: HTMLElement | null): void {
    this.progress_view?.element.remove();
    this.progress_view = null;
    this.status_slot = slot;
    this.render_progress();
  }

  /** Keeps the notices and the progress pill off the active cell after the selection or the view moved. */
  reposition(): void {
    const pill = this.status_slot === null ? this.progress_view?.element : undefined;
    if (this.stack.hidden && pill === undefined) return;
    const active = this.options.activeCell();
    const cell = active && this.options.cellRect(active.row, active.col);
    const header = `${this.options.headerHeight()}px`;
    const bottom = `${this.options.bottomInset()}px`;
    if (!this.stack.hidden) {
      this.stack.style.setProperty("--sheetwrite-notices-bottom", bottom);
      this.stack.toggleAttribute("data-narrow", this.options.host.clientWidth < NARROW_WIDTH);
      this.stack.removeAttribute("data-placement");
      if (cell !== null && overlaps(cell, this.stack.getBoundingClientRect())) {
        this.stack.dataset.placement = "top";
        this.stack.style.setProperty("--sheetwrite-notices-top", header);
      }
      this.fit();
    }
    if (pill) {
      pill.style.setProperty("--sheetwrite-notices-top", header);
      pill.style.setProperty("--sheetwrite-notices-bottom", bottom);
      pill.removeAttribute("data-placement");
      if (cell !== null && overlaps(cell, pill.getBoundingClientRect())) {
        pill.dataset.placement = "bottom";
      }
    }
  }

  private card(options: NoticeOptions): HTMLElement {
    const kind = options.kind ?? "info";
    const icons = this.options.icons();
    const element = h(
      "div",
      {
        class: "sheetwrite-toast sheetwrite-notice",
        "data-kind": kind,
        "data-motion": "rise",
        role: "group",
      },
      h(
        "span",
        { class: "sheetwrite-notice-icon", "aria-hidden": "true" },
        iconNode(ICONS[kind], icons),
      ),
      h("p", "sheetwrite-notice-message", options.message),
    );
    element.setAttribute("aria-label", options.message);
    const action = options.action;
    if (action) {
      const button = h(
        "button",
        { type: "button", class: "sheetwrite-notice-action" },
        action.label,
      );
      button.addEventListener("click", () => {
        this.dismiss_element(element);
        action.run();
        // The notice is gone with its button; the grid keeps the keys, so Ctrl+Z undoes the action.
        this.focus_grid();
      });
      element.append(button);
    }
    const close = h(
      "button",
      {
        type: "button",
        class: "sheetwrite-notice-close",
        "aria-label": "Dismiss",
        title: "Dismiss",
      },
      iconNode("close", icons),
    );
    close.addEventListener("click", () => {
      const had_focus = element.contains(document.activeElement);
      this.dismiss_element(element);
      if (had_focus) this.focus_grid();
    });
    element.append(close);
    const duration = options.duration ?? Math.max(NOTICE_MS[kind], action ? NOTICE_MS.warning : 0);
    if (duration > 0) {
      // The time-left bar is the timer: its animation pauses while the
      // pointer is over the notices or the focus is in them (grid.css), and
      // its end dismisses the notice.
      const timer = h("span", { class: "sheetwrite-notice-timer", "aria-hidden": "true" });
      timer.style.animationDuration = `${duration}ms`;
      timer.addEventListener("animationend", () => this.dismiss_element(element));
      element.append(timer);
    }
    return element;
  }

  private show(entry: ShownNotice): void {
    this.shown.push(entry);
    this.stack.append(entry.element);
    this.stack.hidden = false;
    const kind = entry.options.kind ?? "info";
    const urgent = kind === "warning" || kind === "error";
    this.announce(urgent ? this.assertive : this.polite, entry.options.message);
    this.reposition();
  }

  private dismiss_element(element: HTMLElement): void {
    const entry = this.shown.find((candidate) => candidate.element === element);
    if (entry) this.dismiss(entry);
  }

  private dismiss(entry: ShownNotice): void {
    const waiting = this.waiting.indexOf(entry);
    if (waiting !== -1) {
      this.waiting.splice(waiting, 1);
      return;
    }
    const index = this.shown.indexOf(entry);
    if (index === -1) return;
    this.shown.splice(index, 1);
    // The newest waiting notice takes the freed place, above the shown ones.
    const next = this.waiting.pop();
    if (next) {
      this.shown.unshift(next);
      this.stack.prepend(next.element);
      this.fit();
    }
    const { element } = entry;
    leave(element, () => {
      element.remove();
      if (this.shown.length === 0) this.stack.hidden = true;
    });
  }

  /** Moves the oldest shown notice to the waiting ones; its time starts again when it shows. */
  private park_oldest(): void {
    const oldest = this.shown.shift();
    if (oldest === undefined) return;
    oldest.element.remove();
    this.waiting.push(oldest);
    if (this.waiting.length > MAX_WAITING) this.waiting.shift();
  }

  /**
   * Parks the oldest shown notices until the rest fit between the column
   * headers and the bottom of the cells, so no notice is ever cut off.
   */
  private fit(): void {
    // The stack keeps the same gap from the header and the bottom as from the side.
    const gap = Number.parseFloat(getComputedStyle(this.stack).insetInlineEnd) || 0;
    const room =
      this.options.host.clientHeight -
      this.options.headerHeight() -
      this.options.bottomInset() -
      2 * gap;
    while (this.shown.length > 1 && this.stack.offsetHeight > room) this.park_oldest();
  }

  /** Sets a live region's text; an empty frame first makes a repeated message read again. */
  private announce(region: HTMLElement, message: string): void {
    region.textContent = "";
    const frame = requestAnimationFrame(() => {
      this.frames.delete(frame);
      region.textContent = message;
    });
    this.frames.add(frame);
  }

  private schedule_progress(): void {
    if (this.progress_timer !== undefined || this.progress_visible) {
      this.render_progress();
      return;
    }
    this.progress_timer = window.setTimeout(() => {
      this.progress_timer = undefined;
      const first = this.tasks[0];
      if (first === undefined) return;
      this.progress_visible = true;
      this.progress_shown_at = performance.now();
      this.render_progress();
      this.announce(this.polite, first.options.message);
    }, PROGRESS_DELAY_MS);
  }

  private finish_progress(task: RunningTask): void {
    if (this.tasks.length > 0) {
      this.render_progress();
      return;
    }
    window.clearTimeout(this.progress_timer);
    this.progress_timer = undefined;
    if (!this.progress_visible) return;
    const remove = (): void => {
      this.progress_removal = undefined;
      if (this.tasks.length > 0) return;
      this.progress_visible = false;
      this.progress_view?.element.remove();
      this.progress_view = null;
      this.announce(this.polite, `${task.options.message}: done`);
    };
    const left = PROGRESS_MIN_MS - (performance.now() - this.progress_shown_at);
    if (left > 0) this.progress_removal = window.setTimeout(remove, left);
    else remove();
  }

  /** Draws the earliest task where progress shows; more tasks add to its words. */
  private render_progress(): void {
    const task = this.tasks[0];
    if (task === undefined || !this.progress_visible) return;
    const view = (this.progress_view ??= this.status_slot ? status_view() : this.pill_view());
    const slot = this.status_slot;
    if (slot !== null && view.element.nextSibling !== slot) slot.before(view.element);
    if (slot === null && view.element.parentElement === null) {
      this.options.host.append(view.element);
      this.reposition();
    }

    const { message, value, count, cancel } = task.options;
    const percent = value === undefined ? null : Math.round(Math.min(1, Math.max(0, value)) * 100);
    const extra = this.tasks.length - 1;
    const words = [
      percent === null ? message : `${message}: ${percent}%`,
      count === undefined ? null : `${count} left`,
      extra > 0 ? `+${extra}` : null,
    ];
    view.label.textContent = words.filter((word) => word !== null).join(" · ");
    if (view.cancel) view.cancel.hidden = cancel === undefined;
    view.element.toggleAttribute("data-indeterminate", percent === null);
    view.bar.setAttribute("aria-label", message);
    if (percent === null) {
      view.bar.removeAttribute("aria-valuenow");
      view.bar.removeAttribute("aria-valuetext");
      return;
    }
    view.bar.setAttribute("aria-valuenow", String(percent));
    view.bar.setAttribute("aria-valuetext", `${percent}%`);
    view.element.style.setProperty("--sheetwrite-progress-value", `${percent}%`);
  }

  /** The prominent form: a pill under the column headers, with Cancel for cancelable work. */
  private pill_view(): ProgressView {
    const label = h("span", "sheetwrite-progress-label");
    const bar = progress_bar("sheetwrite-progress-track");
    const cancel = h("button", { type: "button", class: "sheetwrite-progress-cancel" }, "Cancel");
    cancel.addEventListener("click", () => this.tasks[0]?.options.cancel?.());
    const element = h(
      "div",
      { class: "sheetwrite-progress-pill", role: "group" },
      h("span", { class: "sheetwrite-progress-spinner", "aria-hidden": "true" }),
      label,
      cancel,
      bar,
    );
    return { element, bar, label, cancel };
  }

  /** Gives the keyboard back to the grid. */
  private focus_grid(): void {
    this.options.host.focus({ preventScroll: true });
  }

  private destroy(): void {
    window.clearTimeout(this.progress_timer);
    window.clearTimeout(this.progress_removal);
    for (const frame of this.frames) cancelAnimationFrame(frame);
    this.frames.clear();
    this.tasks.length = 0;
    this.shown.length = 0;
    this.progress_view?.element.remove();
    this.stack.remove();
    this.polite.remove();
    this.assertive.remove();
  }
}

/** An element with the progressbar role, its fill inside it. */
function progress_bar(class_name: string): HTMLElement {
  return h(
    "span",
    { class: class_name, role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100" },
    h("span", "sheetwrite-progress-fill"),
  );
}

/** The status-bar form: its words, then its track, as one progressbar. */
function status_view(): ProgressView {
  const label = h("span", "sheetwrite-progress-label");
  const element = h(
    "div",
    {
      class: "sheetwrite-progress",
      role: "progressbar",
      "aria-valuemin": "0",
      "aria-valuemax": "100",
    },
    label,
    h("span", "sheetwrite-progress-track", h("span", "sheetwrite-progress-fill")),
  );
  return { element, bar: element, label, cancel: null };
}

/** Notice centres by grid, so the shell built around a grid finds its grid's. */
const centers = new WeakMap<object, NoticeCenter>();

export function attachNoticeCenter(grid: Grid, options: NoticeHost): NoticeCenter {
  const center = new NoticeCenter(options);
  centers.set(grid, center);
  const reposition = (): void => center.reposition();
  options.lifetime.add(grid.on("selection", reposition));
  // Scroll does not bubble; the capture sees the grid's scroller inside the host.
  options.host.addEventListener("scroll", reposition, {
    capture: true,
    passive: true,
    signal: options.lifetime.signal,
  });
  return center;
}

export function noticeCenterFor(grid: object): NoticeCenter | undefined {
  return centers.get(grid);
}
