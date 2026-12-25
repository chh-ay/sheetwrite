import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import type { Grid } from "@sheetwrite/core";
import { createSignal, onCleanup, onMount, Show } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { errorText } from "../../lib/errors.js";
import { observeSiteTheme } from "../../lib/site-theme.js";
import { ActionError } from "../../lib/use-action.js";
import { PLANNER } from "./react/guide.js";
import type { MountStackApp, StackApp, StackAppId } from "./stack-apps.js";

export const STACK_APPS: Readonly<Record<StackAppId, StackApp>> = { react: PLANNER };

const MOUNTS: Readonly<Record<StackAppId, () => Promise<{ mount: MountStackApp }>>> = {
  react: () => import("./react/mount.js"),
};

/** How far beside the selection's corner a press still means the corner, in pixels. */
const NEAR = 40;
const corner = () => document.querySelector<HTMLElement>("#stack-app .sheetwrite-fill-handle");

const indent = (line: string): number => line.length - line.trimStart().length;

/** The shown file's lines, or those of the block that starts with `start`. */
function codeLines(start?: string): HTMLElement[] {
  const lines = [...document.querySelectorAll<HTMLElement>("#stack-code .ec-line")];
  const texts = lines.map((line) => line.textContent ?? "");
  const first = start === undefined ? 0 : texts.findIndex((text) => text.includes(start));
  let end = lines.length;
  if (start !== undefined) {
    const depth = indent(texts[first] ?? "");
    end = first + 1;
    while (end < texts.length && (texts[end]?.trim() === "" || indent(texts[end] ?? "") > depth))
      end++;
    // The line that closes the block belongs to it.
    end++;
  }
  return lines.slice(first, end).filter((line) => line.textContent?.trim());
}

/** Starts the app in its place on the page, and leads through it: one thing at a time. */
export function StackGuide(props: { readonly app: StackAppId }) {
  const { steps, end } = STACK_APPS[props.app];
  const [grid, set_grid] = createSignal<Grid>();
  const [at, set_at] = createSignal(0);
  const [is_done, set_done] = createSignal(false);
  const [is_open, set_open] = createSignal(false);
  /** The reader selected other cells than the step speaks of. */
  const [is_lost, set_lost] = createSignal(false);
  const [error, set_error] = createSignal<string | null>(null);
  const step = () => steps[at()];
  /** The selection the step speaks of. */
  let place = "";

  const show_code = (lit: readonly HTMLElement[] = []): void => {
    const code = document.getElementById("stack-code");
    if (code === null) return;
    code.hidden = false;
    set_open(true);
    for (const line of code.querySelectorAll<HTMLElement>("[data-lit]")) delete line.dataset.lit;
    for (const line of lit) line.dataset.lit = "";
    const file = code.querySelector<HTMLElement>(".sw-stack__file");
    const first = lit[0];
    if (file === null) return;
    file.scrollTop =
      first === undefined
        ? 0
        : file.scrollTop +
          first.getBoundingClientRect().top -
          file.getBoundingClientRect().top -
          file.clientHeight / 4;
    file.focus({ preventScroll: true });
  };
  const hide_code = (): void => {
    const code = document.getElementById("stack-code");
    if (code !== null) code.hidden = true;
    set_open(false);
  };
  /** Selects the step's cells, ready for the reader's keys and hand. */
  const show_place = (): void => {
    const sheet = grid();
    const start = step()?.start;
    set_lost(false);
    if (sheet === undefined || start === undefined) return;
    start(sheet);
    place = JSON.stringify(sheet.getSelection());
    document
      .querySelector<HTMLElement>("#stack-app main [tabindex]")
      ?.focus({ preventScroll: true });
    // A wide window shows the whole sheet; a narrow page may have to scroll to it.
    if (matchMedia("(min-width: 72rem)").matches) return;
    requestAnimationFrame(() =>
      corner()?.scrollIntoView({ behavior: "smooth", block: "nearest", inline: "nearest" }),
    );
  };
  const go_on = (): void => {
    const sheet = grid();
    if (sheet === undefined) return;
    hide_code();
    step()?.next?.act(sheet);
    set_at(at() + 1);
    set_done(step()?.isDone(sheet) ?? false);
    if (!is_done()) show_place();
  };

  onMount(() => {
    const host = document.getElementById("stack-app");
    if (host === null) return;

    let is_gone = false;
    let running: ReturnType<MountStackApp> | undefined;
    const on_grid = (sheet: Grid): void => {
      set_grid(sheet);
      sheet.on("change", () => {
        if (step()?.isDone(sheet)) set_done(true);
      });
    };
    MOUNTS[props.app]()
      .then(({ mount }) => {
        if (!is_gone) running = mount(host, siteGridTheme(host), on_grid);
      })
      .catch((cause: unknown) => set_error(errorText(cause)));
    const stop_theme = observeSiteTheme(() => running?.setTheme(siteGridTheme(host)));

    // A press just beside the corner selects other cells; it meant the corner.
    let is_near = false;
    const on_press = (event: PointerEvent): void => {
      const box = corner()?.getBoundingClientRect();
      is_near =
        box !== undefined && Math.hypot(event.clientX - box.x, event.clientY - box.y) < NEAR;
    };
    const on_release = (): void => {
      setTimeout(() => {
        if (is_done() || step()?.start === undefined) return;
        const is_elsewhere = JSON.stringify(grid()?.getSelection()) !== place;
        if (is_elsewhere && is_near && !is_lost()) show_place();
        else set_lost(is_elsewhere);
      });
    };
    host.addEventListener("pointerdown", on_press, { capture: true });
    window.addEventListener("pointerup", on_release);

    const close = document.querySelector("#stack-code > button");
    close?.addEventListener("click", hide_code);
    const on_key = (event: KeyboardEvent): void => {
      if (event.key === "Escape" && is_open()) hide_code();
    };
    document.addEventListener("keydown", on_key);

    onCleanup(() => {
      is_gone = true;
      stop_theme();
      host.removeEventListener("pointerdown", on_press, { capture: true });
      window.removeEventListener("pointerup", on_release);
      close?.removeEventListener("click", hide_code);
      document.removeEventListener("keydown", on_key);
      running?.unmount();
    });
  });

  return (
    <section
      aria-label="What to do"
      aria-live="polite"
      class="sw-stack__guide"
      data-pull={step()?.isPull && !is_done() && !is_lost() ? "" : undefined}
    >
      <Show
        fallback={
          <>
            <h2>
              {STACK_APPS[props.app].file}: {codeLines().length} lines
            </h2>
            <p>{end}</p>
            <button class="sw-stack__next" onClick={() => show_code()} type="button">
              Show them
            </button>
          </>
        }
        when={step()}
      >
        {(now) => (
          <>
            <Show
              fallback={
                <>
                  <h2>{now().title}</h2>
                  <Show
                    fallback={
                      <p>
                        You selected other cells.{" "}
                        <button class="sw-stack__link" onClick={show_place} type="button">
                          Show me the place again
                        </button>
                      </p>
                    }
                    when={!is_lost()}
                  >
                    <p>{now().hint}</p>
                  </Show>
                  <Show when={now().act}>
                    {(act) => (
                      <button
                        class="sw-stack__instead"
                        onClick={() => {
                          const sheet = grid();
                          if (sheet !== undefined) act()(sheet);
                        }}
                        type="button"
                      >
                        Do it for me
                      </button>
                    )}
                  </Show>
                </>
              }
              when={is_done()}
            >
              <h2>
                <Icon name="check" /> {now().result}
              </h2>
              <p>{now().why}</p>
              <p>
                <Show
                  fallback={
                    <>
                      <strong>0</strong> lines of yours
                    </>
                  }
                  when={now().lines}
                >
                  {(start) => (
                    <button
                      class="sw-stack__link"
                      onClick={() => show_code(codeLines(start()))}
                      type="button"
                    >
                      <strong>{codeLines(start()).length}</strong> lines of yours: show them
                    </button>
                  )}
                </Show>
              </p>
              <button class="sw-stack__next" onClick={go_on} type="button">
                {now().next?.label ?? "Next"}
              </button>
            </Show>
          </>
        )}
      </Show>
      <ActionError error={error()} />
    </section>
  );
}
