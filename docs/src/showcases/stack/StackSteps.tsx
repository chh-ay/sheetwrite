import { siteGridTheme } from "@docs/showcases/site-grid-theme.js";
import { createSignal, For, onCleanup, onMount } from "solid-js";

import { Icon } from "../../components/Icon.js";
import { PackageCommand } from "../../components/PackageCommand.js";
import { errorText } from "../../lib/errors.js";
import { observeSiteTheme } from "../../lib/site-theme.js";
import { ActionError } from "../../lib/use-action.js";
import { ShowcaseAction, ShowcaseActions } from "../layout/ShowcaseLayout.js";
import { STACK_APPS, type MountStackApp, type StackAppId, type StackStep } from "./stack-apps.js";

const MOUNTS: Readonly<Record<StackAppId, () => Promise<{ mount: MountStackApp }>>> = {
  react: () => import("./react/mount.js"),
};

const indent = (line: string): number => line.length - line.trimStart().length;

/** Lights the blocks of code that `starts` name; returns the function that clears them. */
function light(code: HTMLElement, starts: readonly string[]): () => void {
  const lines = [...code.querySelectorAll<HTMLElement>(".ec-line")];
  const texts = lines.map((line) => line.textContent ?? "");
  const lit: HTMLElement[] = [];
  for (const start of starts) {
    const first = texts.findIndex((text) => text.includes(start));
    if (first < 0) continue;
    const depth = indent(texts[first] ?? "");
    let end = first + 1;
    while (end < texts.length && indent(texts[end] ?? "") > depth) end++;
    // The line that closes the block belongs to it.
    if (end > first + 1) end++;
    lit.push(...lines.slice(first, end));
  }
  for (const line of lit) line.dataset.lit = "";
  const first = lit[0];
  if (first !== undefined) {
    const inside = first.getBoundingClientRect().top - code.getBoundingClientRect().top;
    code.scrollTo({ top: code.scrollTop + inside - code.clientHeight / 4, behavior: "smooth" });
  }
  return () => {
    for (const line of lit) delete line.dataset.lit;
  };
}

/** Starts the app in its place on the page, and shows its steps. */
export function StackSteps(props: { readonly app: StackAppId; readonly name: string }) {
  const { steps, packages } = STACK_APPS[props.app];
  const [ready, set_ready] = createSignal(false);
  const [error, set_error] = createSignal<string | null>(null);
  const [done, set_done] = createSignal<readonly boolean[]>(steps.map(() => false));
  let app: HTMLElement | null = null;
  let code: HTMLElement | null = null;
  let clear: (() => void) | undefined;

  const show_code = (step: StackStep): (() => void) => {
    clear?.();
    clear = code === null ? undefined : light(code, step.lights);
    return () => clear?.();
  };
  const finish = (index: number): void => {
    if (done()[index]) return;
    set_done(done().map((is_done, at) => is_done || at === index));
  };
  const press = (step: StackStep): void => {
    const button = [...(app?.querySelectorAll("button") ?? [])].find(
      (candidate) => candidate.textContent === step.press?.button,
    );
    button?.click();
    show_code(step);
  };

  onMount(() => {
    app = document.getElementById("stack-app");
    code = document.getElementById("stack-code");
    const host = app;
    if (host === null) return;

    let is_gone = false;
    let running: ReturnType<MountStackApp> | undefined;
    MOUNTS[props.app]()
      .then(({ mount }) => {
        if (is_gone) return;
        running = mount(host, siteGridTheme(host));
        set_ready(true);
      })
      .catch((cause: unknown) => set_error(errorText(cause)));
    const stop_theme = observeSiteTheme(() => running?.setTheme(siteGridTheme(host)));

    // The reader's own work in the app does a step too: its result on the page changes.
    let before: (string | undefined)[] = [];
    let is_pressing = false;
    const read = () =>
      steps.map(({ watch }) =>
        watch === undefined ? undefined : (host.querySelector(watch)?.textContent ?? undefined),
      );
    const observer = new MutationObserver(() => {
      const now = read();
      // A new size changes the price as well; what the reader did is the earlier step.
      const changed = steps.findIndex(
        (_, index) => before[index] !== undefined && before[index] !== now[index],
      );
      before = now;
      const step = steps[changed];
      if (step === undefined || is_pressing) return;
      finish(changed);
      show_code(step);
    });
    observer.observe(host, { childList: true, characterData: true, subtree: true });

    // A press on the app's own button is the step as well.
    const on_click = (event: MouseEvent): void => {
      const text = (event.target as Element).closest("button")?.textContent;
      const index = steps.findIndex((step) => step.press?.button === text);
      const step = steps[index];
      if (step === undefined) return;
      is_pressing = true;
      requestAnimationFrame(() => {
        is_pressing = false;
      });
      finish(index);
      show_code(step);
    };
    // Before the app's own listener, whose result the observer sees.
    host.addEventListener("click", on_click, { capture: true });

    onCleanup(() => {
      is_gone = true;
      stop_theme();
      observer.disconnect();
      host.removeEventListener("click", on_click, { capture: true });
      running?.unmount();
    });
  });

  return (
    <>
      <ShowcaseActions>
        <For each={steps}>
          {(step, index) =>
            step.press === undefined ? (
              <ShowcaseAction
                done={done()[index()] ?? false}
                hint={step.hint}
                marks={() => show_code(step)}
                title={step.title}
              />
            ) : (
              <ShowcaseAction
                disabled={!ready()}
                done={done()[index()] ?? false}
                hint={step.hint}
                label={step.press.label}
                marks={() => show_code(step)}
                onClick={() => press(step)}
                primary={index() === 0}
                title={step.title}
              />
            )
          }
        </For>
        <ShowcaseAction
          hint={
            <a class="sw-link-arrow" href={`/docs/frameworks/${props.app}/`}>
              Read the {props.name} guide
              <Icon name="arrow-right" />
            </a>
          }
          title={`Put it in your ${props.name} app`}
        >
          <PackageCommand packages={packages} />
        </ShowcaseAction>
      </ShowcaseActions>
      <ActionError error={error()} />
    </>
  );
}
