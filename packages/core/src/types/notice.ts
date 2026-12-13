// Notice and progress contracts for `Grid.notify` and `Grid.progress`.
// No runtime values live here.

/** Where work shows its progress; see `GridOptions.progress`. */
export type ProgressPresentation = "statusBar" | "prominent";

/** The kind of a notice: its icon, its colour, how long it stays and how urgently a screen reader reads it. */
export type NoticeKind = "info" | "success" | "warning" | "error";

/** A notice's one button, such as Undo or Try again; it dismisses the notice. */
export interface NoticeAction {
  /** The button's words, such as `Undo`. */
  readonly label: string;
  /** Runs when the button is pressed, after the notice is dismissed. */
  readonly run: () => void;
}

/** A notice for `Grid.notify`. */
export interface NoticeOptions {
  /** What happened, in one sentence. */
  readonly message: string;
  /** Defaults to `"info"`. */
  readonly kind?: NoticeKind;
  readonly action?: NoticeAction;
  /**
   * Milliseconds the notice stays while the pointer is not over the notices
   * and the focus is not in them; 0 keeps it until it is dismissed. Defaults
   * to 5 s for info and success, 8 s for a warning or a notice with an
   * action, and 10 s for an error.
   */
  readonly duration?: number;
}

/** A notice that shows, or waits for a place among the shown ones. */
export interface Notice {
  /** Removes the notice; nothing happens when it is already gone. */
  dismiss(): void;
}

/** Long work for `Grid.progress`. */
export interface ProgressOptions {
  /** What runs, such as `Importing Sales.xlsx`. */
  readonly message: string;
  /** Share done, from 0 to 1; leave it out while the share is not known. */
  readonly value?: number;
  /** Items still to go, such as the async results a sheet waits on. */
  readonly count?: number;
  /** Stops the work; given, the prominent presentation shows Cancel. */
  readonly cancel?: () => void;
}

/** Running work that shows its progress. */
export interface ProgressTask {
  /** Changes what shows: a new share done, count or message. */
  update(changes: Partial<ProgressOptions>): void;
  /** Ends the work and removes its progress; `outcome`, given, shows as a notice. */
  done(outcome?: NoticeOptions): void;
}
