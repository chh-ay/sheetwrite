import {
  children,
  createEffect,
  createSignal,
  createUniqueId,
  For,
  type JSX,
  onCleanup,
  Show,
} from "solid-js";

import { Icon, type IconName } from "../../components/Icon.js";
import { Button } from "../ui/Button.js";

/*
 * The one layout every showcase uses: a short task statement, the live demo as
 * the main element (the app in its window, and its "Try it" steps on the page
 * beside it on a wide screen, one step at a time under it on a narrow one),
 * an optional band of secondary controls under it, then the code that
 * produced it.
 *
 * The page itself (`ShowcasePage.tsx`) renders on the server only. The stage
 * (the demo and its panel) is the page's island: `ShowcaseStage` and the panel
 * pieces below render inside it. Styles: @docs/styles/showcase-layout.css.
 */

export interface ShowcaseStageProps {
  /** Accessible name of the demo region. */
  readonly demoLabel: string;
  /** The workbook or app the demo shows, named in a window bar above it. */
  readonly demoTitle?: string;
  /** Small controls that belong to the demo window itself (a width toggle, a status). */
  readonly demoActions?: JSX.Element;
  /**
   * The "Try it" steps ({@link ShowcaseActions}): beside the app's window,
   * so each action and the cells it changes are in view together.
   */
  readonly actions?: JSX.Element;
  /** The live demo: the page's main element, in the app's window. */
  readonly demo: JSX.Element;
  /** The side panel: one or more {@link ShowcaseControlGroup}s. */
  readonly controls?: JSX.Element;
}

/** The demo and its side panel, rendered inside the showcase's island. */
export function ShowcaseStage(props: ShowcaseStageProps) {
  // JSX props are getters that create their elements on each read, and a
  // hydrating island must create each element once: test for a prop by its
  // key, and read it only where it renders.
  const has_controls = "controls" in props;
  return (
    <div class="sw-showcase__stage" data-has-controls={has_controls}>
      <section aria-label={props.demoLabel} class="sw-showcase__demo">
        <div class="sw-showcase__app">
          {props.demo}
          <Show when={"demoActions" in props}>
            <footer class="sw-showcase__demo-bar">
              <span class="sw-showcase__demo-title">
                <Icon name="sheet" />
                {props.demoTitle}
              </span>
              {props.demoActions}
            </footer>
          </Show>
        </div>
        {props.actions}
      </section>
      <Show when={has_controls}>
        <aside aria-label="Controls" class="sw-showcase__controls">
          {props.controls}
        </aside>
      </Show>
    </div>
  );
}

export interface ShowcaseControlGroupProps {
  readonly title: string;
  /** One short sentence on what the controls change. */
  readonly description?: JSX.Element;
  readonly children: JSX.Element;
}

/** A titled group of controls in the side panel. */
export function ShowcaseControlGroup(props: ShowcaseControlGroupProps) {
  return (
    <section class="sw-showcase__control-group">
      <h2 class="sw-showcase__control-title">{props.title}</h2>
      <Show when={"description" in props}>
        <p class="sw-showcase__control-description">{props.description}</p>
      </Show>
      <div class="sw-showcase__control-body">{props.children}</div>
    </section>
  );
}

export interface ShowcaseSectionProps {
  readonly id: string;
  readonly title: string;
  readonly children: JSX.Element;
  /** The diagram the text explains, beside it at wide widths. */
  readonly figure?: JSX.Element;
  /**
   * How the text and its figure share the row: the text beside the figure
   * (`beside`, the default), half the row each for a panel of controls
   * (`half`), or the figure under the heading at full width, for a section
   * whose own content is one small control (`stack`).
   */
  readonly layout?: "beside" | "half" | "stack";
}

/** A section of explanation; with a figure, the text sits beside its picture. */
export function ShowcaseSection(props: ShowcaseSectionProps) {
  const has_figure = "figure" in props;
  const layout = props.layout ?? "beside";
  return (
    <section
      aria-labelledby={props.id}
      class="sw-showcase__section sw-prose"
      data-figure={has_figure ? layout : undefined}
    >
      <h2 class="sw-showcase__section-title" id={props.id}>
        {props.title}
      </h2>
      <Show fallback={props.children} when={has_figure}>
        <div class="sw-showcase__section-text">{props.children}</div>
        <figure class="sw-showcase__figure">{props.figure}</figure>
      </Show>
    </section>
  );
}

/** One label and live value in a {@link ShowcaseReadout}. */
export interface ShowcaseReadoutItem {
  readonly label: string;
  readonly value: JSX.Element;
}

/** A live label → value list for the side panel, such as timings or the current selection. */
export function ShowcaseReadout(props: { readonly items: readonly ShowcaseReadoutItem[] }) {
  return (
    <dl class="sw-showcase__readout">
      <For each={props.items}>
        {(item) => (
          <div>
            <dt>{item.label}</dt>
            <dd>{item.value}</dd>
          </div>
        )}
      </For>
    </dl>
  );
}

/**
 * The "Try it" steps of a demo: numbered {@link ShowcaseAction}s, then `extra`,
 * an unnumbered control such as Undo. Beside the app on a wide screen they
 * list every step. Under it on a narrow screen they are one compact block:
 * the step that shows, with the pager that says which it is and moves to the
 * one before or after. The steps stay one ordered list at every width; the
 * stylesheet shows the one marked `data-shown`.
 */
export function ShowcaseActions(props: {
  readonly children: JSX.Element;
  readonly extra?: JSX.Element;
}) {
  const steps = children(() => props.children);
  const step_count = () => steps.toArray().length;
  const [shown_step, set_shown_step] = createSignal(0);
  const title_id = createUniqueId();
  // On a phone the steps are a sheet at the lower edge: closed it names the step, open it shows how.
  const [open, set_open] = createSignal(false);

  createEffect(() => {
    const shown = shown_step();
    steps.toArray().forEach((step, index) => {
      if (step instanceof HTMLElement) step.toggleAttribute("data-shown", index === shown);
    });
  });

  return (
    <div
      aria-labelledby={title_id}
      class="sw-showcase__try"
      data-open={open() ? "" : undefined}
      role="group"
    >
      <button
        aria-expanded={open()}
        class="sw-showcase__try-toggle"
        onClick={() => set_open(!open())}
        type="button"
      >
        Try it
      </button>
      <div class="sw-showcase__try-pane">
        <span class="sw-showcase__try-title" id={title_id}>
          Try it
        </span>
        <ol class="sw-showcase__try-steps">{steps()}</ol>
        <Show when={"extra" in props}>
          <div class="sw-showcase__try-extra">{props.extra}</div>
        </Show>
      </div>
      <Show when={step_count() > 1}>
        <div class="sw-showcase__try-pager">
          <span aria-live="polite">
            {shown_step() + 1} of {step_count()}
          </span>
          <button
            aria-label="Previous step"
            class="sheetwrite-icon-button"
            data-variant="ghost"
            disabled={shown_step() === 0}
            onClick={() => set_shown_step(shown_step() - 1)}
            type="button"
          >
            <Icon name="arrow-left" />
          </button>
          <button
            aria-label="Next step"
            class="sheetwrite-icon-button"
            data-variant="ghost"
            disabled={shown_step() === step_count() - 1}
            onClick={() => set_shown_step(shown_step() + 1)}
            type="button"
          >
            <Icon name="arrow-right" />
          </button>
        </div>
      </Show>
    </div>
  );
}

export interface ShowcaseActionProps {
  /** What the step is for, in a few plain words: "Edit a number". */
  readonly title: string;
  /** The label of the button that performs the step, with `onClick`: "Add 45 to North, Jun". */
  readonly label?: string;
  readonly onClick?: () => void;
  readonly icon?: IconName;
  readonly disabled?: boolean;
  /** What the grid says about the step. With it, only the grid ticks the step, never a press; a tick stays. */
  readonly done?: boolean;
  /** The step is a toggle, and this is its state. */
  readonly pressed?: boolean;
  /** The step's button is the demo's one main action, so it is the filled one. */
  readonly primary?: boolean;
  readonly testId?: string;
  /** One line on how to do the step, or what it shows: "Or type over any number". */
  readonly hint?: JSX.Element;
  /** The live result, on the hint's line: "Large orders: 729 → 812". */
  readonly result?: JSX.Element;
  /** A control that does the step in place of a button, such as a select. */
  readonly children?: JSX.Element;
  /**
   * Marks the cells the step names in the sheet, and returns the function
   * that clears the mark: called while the reader points at the step or has
   * the keyboard's focus in it.
   */
  readonly marks?: () => (() => void) | undefined;
}

/** What a reader presses in a step's control to do the step; a select's own button only opens its list. */
const STEP_ACTED = 'button:not([aria-haspopup]), [role="option"]';

/**
 * One numbered step of {@link ShowcaseActions}: its title, the control that
 * does it, then one line of hint and live result. A step the reader has done
 * shows a check in place of its number.
 */
export function ShowcaseAction(props: ShowcaseActionProps) {
  const has_button = "onClick" in props;
  const [done, set_done] = createSignal(false);
  let clear_mark: (() => void) | undefined;
  const mark = () => {
    clear_mark ??= props.marks?.();
  };
  const unmark = () => {
    clear_mark?.();
    clear_mark = undefined;
  };
  onCleanup(unmark);
  const grid_ticks = "done" in props;
  createEffect(() => {
    if (props.done) set_done(true);
  });
  // The wrapper only observes what the reader does in the step's controls; it takes no press itself.
  const watch_control = (control: HTMLElement) => {
    if (grid_ticks) return;
    control.addEventListener("click", (event) => {
      if (event.target instanceof Element && event.target.closest(STEP_ACTED) !== null) {
        set_done(true);
      }
    });
    for (const type of ["change", "submit"]) control.addEventListener(type, () => set_done(true));
  };

  return (
    <li
      class="sw-showcase__try-step"
      data-done={done() ? "" : undefined}
      onFocusIn={mark}
      onFocusOut={unmark}
      // A finger has no hover: a touch would leave the mark on until the next touch elsewhere.
      onPointerEnter={(event) => {
        if (event.pointerType === "mouse") mark();
      }}
      onPointerLeave={unmark}
    >
      {/* The step's number, which the stylesheet writes, or its check. */}
      <span aria-hidden="true" class="sw-showcase__try-number">
        <Show when={done()}>
          <Icon name="check" />
        </Show>
      </span>
      <div class="sw-showcase__try-body">
        <span class="sw-showcase__try-label">
          {props.title}
          <Show when={done()}>
            <span class="sw-visually-hidden"> (done)</span>
          </Show>
        </span>
        <Show when={has_button || "children" in props}>
          <div class="sw-showcase__try-control" ref={watch_control}>
            <Show when={has_button}>
              <Button
                aria-pressed={props.pressed}
                class="sw-showcase__try-button"
                data-testid={props.testId}
                disabled={props.disabled}
                onClick={() => props.onClick?.()}
                variant={props.primary ? "primary" : undefined}
              >
                <Show when={props.icon}>{(icon) => <Icon name={icon()} />}</Show>
                {props.label}
              </Button>
            </Show>
            {props.children}
          </div>
        </Show>
        <Show when={"hint" in props || "result" in props}>
          <p class="sw-showcase__try-hint">
            <Show when={"hint" in props}>
              <span class="sw-showcase__try-how">{props.hint}</span>
            </Show>
            <Show when={"result" in props}>
              {" "}
              <output class="sw-showcase__try-result">{props.result}</output>
            </Show>
          </p>
        </Show>
      </div>
    </li>
  );
}

/** Tone of a {@link ShowcaseStatus}. */
export type ShowcaseStatusTone = "ok" | "warn" | "error" | "neutral";

const STATUS_BADGE_TONE: Readonly<Record<ShowcaseStatusTone, string | undefined>> = {
  ok: "accent",
  warn: "warning",
  error: "danger",
  neutral: undefined,
};

/** A short status badge, announced politely when it changes. */
export function ShowcaseStatus(props: {
  readonly tone: ShowcaseStatusTone;
  readonly children: JSX.Element;
}) {
  return (
    <span
      aria-live="polite"
      class="sw-badge"
      data-tone={STATUS_BADGE_TONE[props.tone]}
      role="status"
    >
      {props.children}
    </span>
  );
}

/** One step of a showcase's walkthrough: what to do, how, and what happens. */
export interface ShowcaseStep {
  readonly action: string;
  readonly how: JSX.Element;
  readonly result: JSX.Element;
  /** A control that performs or prepares the step, such as "Go to the order". */
  readonly control?: JSX.Element;
}

/** The "Try it" walkthrough in the side panel: numbered steps with their results. */
export function ShowcaseSteps(props: { readonly steps: readonly ShowcaseStep[] }) {
  return (
    <ol class="sw-showcase__steps">
      <For each={props.steps}>
        {(step) => (
          <li>
            <strong>{step.action}</strong>
            <span>{step.how}</span>
            {step.control}
            <span class="sw-showcase__step-result">
              <Icon name="arrow-right" />
              {step.result}
            </span>
          </li>
        )}
      </For>
    </ol>
  );
}

/** One keyboard shortcut and what it does. */
export interface ShowcaseKey {
  readonly keys: readonly string[];
  readonly does: string;
}

/** The demo's keyboard model, as key caps beside what each does. */
export function ShowcaseKeys(props: { readonly keys: readonly ShowcaseKey[] }) {
  return (
    <dl class="sw-showcase__keys">
      <For each={props.keys}>
        {(entry) => (
          <div>
            <dt>
              <For each={entry.keys}>{(key) => <kbd>{key}</kbd>}</For>
            </dt>
            <dd>{entry.does}</dd>
          </div>
        )}
      </For>
    </dl>
  );
}
