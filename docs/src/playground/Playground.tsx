import { type CodeToken, tokenizeCode } from "@docs/lib/code-tokens.js";
import type { ExampleError } from "@docs/playground/example-error.js";
import { EDITOR_HINT, expectedResultHeight } from "@docs/playground/layout.js";
import {
  type ConsoleEntry,
  followSiteTheme,
  frameDocument,
  runExample,
  watchFrameHeight,
} from "@docs/playground/run-example.js";
import type { TypeChecker, TypeCheckState } from "@docs/playground/type-check.js";
import {
  createEffect,
  createMemo,
  createSignal,
  createUniqueId,
  For,
  Index,
  on,
  onCleanup,
  onMount,
  Show,
} from "solid-js";

import { HighlightedCode } from "../components/HighlightedCode.js";

/**
 * The editor and live result of a runnable example, shown after "Try it"
 * (see components/RunnableCode.tsx). Each run gets a new frame: the code is
 * compiled, the packages it imports load in the frame, and the example's
 * grid, console output and errors show under the code.
 */

interface PlaygroundProps {
  /** The example as the page shows it; Reset returns to it. */
  readonly source: string;
  readonly title: string | undefined;
}

/** One run of the example: a new frame for each. */
interface Run {
  readonly id: number;
  readonly code: string;
}

/** What the current run is doing. */
type RunState =
  | { readonly kind: "running" }
  | { readonly kind: "done"; readonly milliseconds: number }
  | { readonly kind: "failed" };

/** How long typing pauses before the code is checked again. */
const TYPE_CHECK_DELAY_MS = 300;

/** Where the reader's choice to check types is kept, so later visits check from the cache. */
const TYPE_CHECK_KEY = "sheetwrite-playground-types";

function type_check_remembered(): boolean {
  try {
    return localStorage.getItem(TYPE_CHECK_KEY) === "on";
  } catch (error) {
    // Storage the browser blocks (private modes, policies) leaves type checking off.
    if (error instanceof DOMException) return false;
    throw error;
  }
}

function remember_type_check(on: boolean): void {
  try {
    if (on) localStorage.setItem(TYPE_CHECK_KEY, "on");
    else localStorage.removeItem(TYPE_CHECK_KEY);
  } catch (error) {
    if (!(error instanceof DOMException)) throw error;
  }
}

/** The live count of type errors. */
function diagnostics_text(count: number): string {
  if (count === 0) return "No type errors";
  return count === 1 ? "1 type error" : `${count} type errors`;
}

/**
 * The loading line. Byte counts would mislead: the site serves the compiler
 * compressed (about 10 MB) while the browser counts its 54 MB decoded, so the
 * line names the download and the bar shows progress when the size is known.
 */
const LOADING_TEXT = "Loading TypeScript, about 10 MB once…";

/** The status line for a run. */
function status_text(state: RunState, entries: number): string {
  if (state.kind === "running") return "Running…";
  if (state.kind === "failed") return "The example stopped with an error.";
  const lines = entries === 1 ? "1 console line" : `${entries} console lines`;
  return `Ran in ${Math.round(state.milliseconds)} ms, ${lines}.`;
}

export function Playground(props: PlaygroundProps) {
  const [code, set_code] = createSignal(props.source);
  const [run, set_run] = createSignal<Run>({ id: 0, code: props.source });
  const [state, set_state] = createSignal<RunState>({ kind: "running" });
  const [error, set_error] = createSignal<ExampleError>();
  const [entries, set_entries] = createSignal<readonly ConsoleEntry[]>([]);
  const [type_check, set_type_check] = createSignal<TypeCheckState>({ kind: "off" });
  const [types_on, set_types_on] = createSignal(false);
  // The compiler never loads before the example's first run has finished.
  const [first_run_done, set_first_run_done] = createSignal(false);
  const [type_line, set_type_line] = createSignal<number>();
  // The checker and its worker load on first use, so a closed type check costs nothing.
  let checker: Promise<TypeChecker> | undefined;
  const type_checker = () =>
    (checker ??= import("@docs/playground/type-check.js").then(
      ({ TypeChecker: Checker }) => new Checker(set_type_check),
    ));
  onCleanup(() => void checker?.then((current) => current.stop()));
  onMount(() => {
    if (type_check_remembered()) {
      set_types_on(true);
      set_type_check({ kind: "waiting" });
    }
  });
  createEffect(() => {
    if (state().kind !== "running") set_first_run_done(true);
  });
  // Checks once on, after the first run, and again when typing pauses.
  createEffect(
    on([types_on, first_run_done, code], ([on_now, ready, source]) => {
      if (!on_now || !ready) return;
      set_type_line(undefined);
      const pause = setTimeout(
        () => void type_checker().then((current) => types_on() && current.check(source)),
        type_check().kind === "checked" ? TYPE_CHECK_DELAY_MS : 0,
      );
      onCleanup(() => clearTimeout(pause));
    }),
  );
  const toggle_types = () => {
    const next = !types_on();
    set_types_on(next);
    remember_type_check(next);
    if (next) {
      set_type_check({ kind: "waiting" });
      return;
    }
    void checker?.then((current) => current.stop());
    set_type_line(undefined);
    set_type_check({ kind: "off" });
  };
  const show_type_error = (line: number) => {
    set_type_line(line);
    show_line(line);
  };
  let editor: HTMLTextAreaElement | undefined;
  const hint_id = createUniqueId();
  const types_id = createUniqueId();
  const cost_id = createUniqueId();
  const title = () => props.title;

  const start = (next: string) => {
    set_entries([]);
    set_error(undefined);
    set_state({ kind: "running" });
    set_run((previous) => ({ id: previous.id + 1, code: next }));
  };
  const reset = () => {
    set_code(props.source);
    start(props.source);
  };
  const show_line = (line: number) => {
    const textarea = editor;
    if (textarea === undefined) return;
    const lines = textarea.value.split("\n");
    const offset = lines.slice(0, line - 1).reduce((total, text) => total + text.length + 1, 0);
    textarea.focus();
    textarea.setSelectionRange(offset, offset + (lines[line - 1]?.length ?? 0));
  };

  return (
    <section aria-label={title() ?? "Runnable example"} class="sw-playground">
      <div class="sw-playground__bar">
        <span class="sw-playground__title">{title() ?? "Example"}</span>
        <button
          class="sw-button"
          data-size="sm"
          data-variant="primary"
          onClick={() => start(code())}
          type="button"
        >
          <svg aria-hidden="true" class="sw-icon" data-size="sm" focusable="false">
            <use href="#sw-icon-play" />
          </svg>
          <span>Run</span>
        </button>
        <button class="sw-button" data-size="sm" onClick={reset} type="button">
          <svg aria-hidden="true" class="sw-icon" data-size="sm" focusable="false">
            <use href="#sw-icon-refresh" />
          </svg>
          <span>Reset</span>
        </button>
        <button
          aria-controls={types_id}
          aria-describedby={cost_id}
          aria-pressed={types_on()}
          class="sw-button sw-playground__types-toggle"
          data-size="sm"
          onClick={toggle_types}
          type="button"
        >
          <svg aria-hidden="true" class="sw-icon" data-size="sm" focusable="false">
            <use href="#sw-icon-code" />
          </svg>
          <span>Check types</span>
          <Show when={!types_on()}>
            <span class="sw-playground__types-cost">10 MB</span>
          </Show>
        </button>
        <span class="sw-visually-hidden" id={cost_id}>
          Downloads TypeScript, about 10 MB, once; later visits check types from the cache.
        </span>
      </div>
      <CodeEditor
        describedBy={hint_id}
        errorLine={error()?.line}
        typeLine={type_line()}
        label={`Code of ${title() ?? "the example"}`}
        onChange={set_code}
        onRun={() => start(code())}
        textarea={(element) => {
          editor = element;
        }}
        value={code()}
      />
      <p class="sw-playground__hint" id={hint_id}>
        {EDITOR_HINT}
      </p>
      <section
        aria-label="Type check"
        class="sw-playground__types"
        hidden={type_check().kind === "off"}
        id={types_id}
      >
        <Show
          when={
            type_check().kind === "loading"
              ? (type_check() as Extract<TypeCheckState, { kind: "loading" }>)
              : undefined
          }
        >
          {(loading) => (
            <div class="sw-playground__types-loading">
              <p role="status">{LOADING_TEXT}</p>
              {/* Without a known size the bar is indeterminate: no `value`. */}
              <Show
                fallback={<progress aria-label="TypeScript download" />}
                when={loading().totalBytes}
              >
                {(total) => (
                  <progress
                    aria-label="TypeScript download"
                    max={total()}
                    value={loading().receivedBytes}
                  />
                )}
              </Show>
            </div>
          )}
        </Show>
        <Show when={type_check().kind === "waiting"}>
          <p class="sw-playground__types-note" role="status">
            Types are checked when the example has run.
          </p>
        </Show>
        <Show
          when={
            type_check().kind === "failed"
              ? (type_check() as Extract<TypeCheckState, { kind: "failed" }>)
              : undefined
          }
        >
          {(failed) => (
            <p class="sw-playground__types-note" role="status">
              Type checking stopped: {failed().message}. Turn it off and on to try again.
            </p>
          )}
        </Show>
        <Show
          when={
            type_check().kind === "checked"
              ? (type_check() as Extract<TypeCheckState, { kind: "checked" }>)
              : undefined
          }
        >
          {(checked) => (
            <>
              <p class="sw-playground__types-count" role="status">
                {diagnostics_text(checked().diagnostics.length)}
              </p>
              <Show when={checked().diagnostics.length > 0}>
                <ol class="sw-playground__types-list">
                  <For each={checked().diagnostics}>
                    {(diagnostic) => (
                      <li>
                        <button
                          class="sw-playground__types-item"
                          aria-current={type_line() === diagnostic.line ? "true" : undefined}
                          onClick={() => show_type_error(diagnostic.line)}
                          type="button"
                        >
                          <svg aria-hidden="true" class="sw-icon" data-size="sm" focusable="false">
                            <use href="#sw-icon-danger" />
                          </svg>
                          <span class="sw-playground__types-line">Line {diagnostic.line}</span>
                          <span class="sw-playground__types-message">{diagnostic.message}</span>
                        </button>
                      </li>
                    )}
                  </For>
                </ol>
              </Show>
            </>
          )}
        </Show>
      </section>
      <Show when={error()}>
        {(failure) => (
          <div class="sw-playground__error" role="alert">
            <svg aria-hidden="true" class="sw-icon" data-size="sm" focusable="false">
              <use href="#sw-icon-warning" />
            </svg>
            <p>
              <strong>{failure().name}</strong> {failure().message}
            </p>
            <Show when={failure().line !== undefined}>
              <button
                class="sw-button"
                data-size="sm"
                data-variant="quiet"
                onClick={() => show_line(failure().line ?? 1)}
                type="button"
              >
                Line {failure().line}
              </button>
            </Show>
          </div>
        )}
      </Show>
      <div class="sw-playground__result">
        <p class="sw-playground__label">
          <span>Result</span>
          <span role="status">{status_text(state(), entries().length)}</span>
        </p>
        {/* Keyed on the run: each run replaces the frame with a new one. */}
        <Show keyed when={run()}>
          {(current) => (
            <ExampleFrame
              code={current.code}
              onConsole={(entry) => set_entries((previous) => [...previous, entry])}
              onError={(failure) => {
                set_error(failure);
                set_state({ kind: "failed" });
              }}
              onFinish={(milliseconds) =>
                set_state((previous) =>
                  previous.kind === "failed" ? previous : { kind: "done", milliseconds },
                )
              }
            />
          )}
        </Show>
        <Show when={entries().length > 0}>
          <ol aria-label="Console output" class="sw-playground__console">
            <For each={entries()}>
              {(entry) => (
                <li data-level={entry.level}>
                  <HighlightedCode code={entry.text} language="typescript" />
                </li>
              )}
            </For>
          </ol>
        </Show>
      </div>
    </section>
  );
}

interface CodeEditorProps {
  readonly value: string;
  readonly label: string;
  readonly describedBy: string;
  /** The example line an error points at, marked in the editor. */
  readonly errorLine: number | undefined;
  /** The line of the type error the reader picked from the list, marked the same way. */
  readonly typeLine: number | undefined;
  /** Receives the text area, so the playground can select an error's line. */
  readonly textarea: (element: HTMLTextAreaElement) => void;
  onChange(value: string): void;
  onRun(): void;
}

/** The highlighted code, one list of tokens per source line. */
function highlighted_lines(code: string): CodeToken[][] {
  const lines: CodeToken[][] = [[]];
  for (const token of tokenizeCode(code, "typescript")) {
    const parts = token.text.split("\n");
    for (const [index, text] of parts.entries()) {
      if (index > 0) lines.push([]);
      if (text.length > 0) lines.at(-1)?.push({ text, role: token.role });
    }
  }
  return lines;
}

/**
 * A text area over the highlighted code, so the code keeps the site's colours
 * while it is edited. Both layers wrap long lines at the same place, as the
 * page's code block does on a phone. The highlighted layer draws each source
 * line as its own block, so the line an error points at is marked whole,
 * however many rows it wraps to. Tab indents; Escape, then Tab, leaves the
 * editor.
 */
function CodeEditor(props: CodeEditorProps) {
  let leaving = false;
  const on_key_down = (event: KeyboardEvent & { currentTarget: HTMLTextAreaElement }) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      props.onRun();
      return;
    }
    if (event.key === "Escape") {
      leaving = true;
      return;
    }
    if (event.key === "Tab" && !event.shiftKey && !leaving) {
      event.preventDefault();
      // insertText keeps the browser's undo history; setRangeText is the fallback.
      if (!document.execCommand("insertText", false, "  ")) {
        event.currentTarget.setRangeText(
          "  ",
          event.currentTarget.selectionStart,
          event.currentTarget.selectionEnd,
          "end",
        );
        props.onChange(event.currentTarget.value);
      }
    }
    leaving = false;
  };
  const lines = createMemo(() => highlighted_lines(props.value));
  return (
    <div class="sw-playground__editor">
      <pre aria-hidden="true">
        <code>
          {/* Lines by position: lines repeat; their position is their identity. */}
          <Index each={lines()}>
            {(tokens, line) => (
              <span
                class="sw-playground__line"
                data-error={
                  line + 1 === props.errorLine || line + 1 === props.typeLine ? "" : undefined
                }
              >
                <For each={tokens()}>
                  {(token) =>
                    token.role === undefined ? (
                      token.text
                    ) : (
                      <span class={`sw-code-${token.role}`}>{token.text}</span>
                    )
                  }
                </For>
              </span>
            )}
          </Index>
        </code>
      </pre>
      <textarea
        aria-describedby={props.describedBy}
        aria-label={props.label}
        autocapitalize="off"
        autocomplete="off"
        autocorrect="off"
        onInput={(event) => props.onChange(event.currentTarget.value)}
        onKeyDown={on_key_down}
        ref={props.textarea}
        spellcheck={false}
        value={props.value}
      />
    </div>
  );
}

interface ExampleFrameProps {
  readonly code: string;
  onConsole(entry: ConsoleEntry): void;
  onError(error: ExampleError): void;
  onFinish(milliseconds: number): void;
}

/** The frame one run of the example runs in, as tall as what the example draws. */
function ExampleFrame(props: ExampleFrameProps) {
  let frame!: HTMLIFrameElement;
  // Until the example draws, the frame takes the height the example gives its grid.
  const [height, set_height] = createSignal<number | undefined>(expectedResultHeight(props.code));
  const frame_source = frameDocument();

  onMount(() => {
    const root = document.documentElement;
    const observer = new MutationObserver(() => void followSiteTheme(frame));
    observer.observe(root, { attributes: true, attributeFilter: ["data-theme"] });
    onCleanup(() => observer.disconnect());
  });

  const start = () => {
    watchFrameHeight(frame, (next) => set_height(next));
    const started = performance.now();
    void runExample(frame, props.code, { console: props.onConsole, error: props.onError }).then(
      (finished) => {
        if (finished) props.onFinish(performance.now() - started);
      },
    );
  };

  return (
    <iframe
      class="sw-playground__frame"
      onLoad={start}
      ref={(element) => {
        frame = element;
      }}
      // Scripts run so the example can; the frame cannot navigate the page or open windows.
      sandbox="allow-scripts allow-same-origin"
      srcdoc={frame_source}
      style={height() === undefined ? undefined : { height: `${height()}px` }}
      title="Example result"
    />
  );
}
