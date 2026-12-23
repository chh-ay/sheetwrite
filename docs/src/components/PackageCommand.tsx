import { readPreference, writePreference } from "@docs/lib/preference-storage.js";
import { createMemo, createSignal, For, onCleanup, onMount, Show } from "solid-js";

import { ActionError, pendingProps, useAction } from "../lib/use-action.js";

const MANAGERS = [
  { id: "npm", program: "npm", subcommand: "install" },
  { id: "pnpm", program: "pnpm", subcommand: "add" },
  { id: "yarn", program: "yarn", subcommand: "add" },
  { id: "bun", program: "bun", subcommand: "add" },
] as const;

type ManagerId = (typeof MANAGERS)[number]["id"];

/** The reader's choice follows them to every command on every page. */
const MANAGER_STORAGE_KEY = "sheetwrite-package-manager";
const MANAGER_EVENT = "sheetwrite:package-manager";
const COPIED_FEEDBACK_MS = 1600;

function is_manager_id(value: unknown): value is ManagerId {
  return MANAGERS.some((manager) => manager.id === value);
}

interface PackageCommandProps {
  /** Space-separated package specifiers, for example "@sheetwrite/core@0.5.1". */
  packages: string;
  /** Optional line under the command, for context such as "Update every package". */
  note?: string;
}

/**
 * An install command in three cells: the package manager as a list, a button to
 * copy, and the command. Markdown install fences become this component at
 * build time (see `install_commands` in lib/mdx-pipeline.ts); release pages
 * render it for the upgrade command.
 */
export function PackageCommand(props: Readonly<PackageCommandProps>) {
  const [manager, set_manager] = createSignal<ManagerId>("npm");
  // The feedback names the copied text, so it shows only while that same
  // command is on screen; another manager's command is not on the clipboard.
  const [copied_command, set_copied_command] = createSignal<string | null>(null);
  let copied_timer: number | undefined;
  const copy = useAction();
  const entry = createMemo(() => MANAGERS.find((item) => item.id === manager()) ?? MANAGERS[0]);
  const command = () => `${entry().program} ${entry().subcommand} ${props.packages}`;
  const copied = () => copied_command() === command();
  let list!: HTMLSelectElement;

  onMount(() => {
    // The list works before this code has loaded: what a reader chose by then counts.
    const early = list.value;
    const stored = readPreference(MANAGER_STORAGE_KEY);
    if (is_manager_id(early) && early !== manager()) choose(early);
    else if (is_manager_id(stored)) set_manager(stored);
    const on_change = (event: Event) => {
      if (event instanceof CustomEvent && is_manager_id(event.detail)) set_manager(event.detail);
    };
    window.addEventListener(MANAGER_EVENT, on_change);
    onCleanup(() => {
      window.removeEventListener(MANAGER_EVENT, on_change);
      window.clearTimeout(copied_timer);
    });
  });

  const choose = (next: ManagerId) => {
    set_manager(next);
    writePreference(MANAGER_STORAGE_KEY, next);
    window.dispatchEvent(new CustomEvent(MANAGER_EVENT, { detail: next }));
  };

  return (
    <figure class="sw-install" data-pagefind-ignore="true">
      <span class="sw-install__manager">
        <select
          aria-label="Package manager"
          autocomplete="off"
          onChange={(event) => {
            const { value } = event.currentTarget;
            if (is_manager_id(value)) choose(value);
          }}
          ref={(element) => {
            list = element;
          }}
        >
          <For each={MANAGERS}>
            {(item) => (
              <option selected={item.id === manager()} value={item.id}>
                {item.id}
              </option>
            )}
          </For>
        </select>
      </span>
      <button
        class="sw-install__copy"
        {...pendingProps(copy.pending)}
        onClick={() => {
          // The command at click time, as the copied text.
          const text = command();
          void copy.run(
            async () => {
              await navigator.clipboard.writeText(text);
              set_copied_command(text);
              window.clearTimeout(copied_timer);
              copied_timer = window.setTimeout(() => set_copied_command(null), COPIED_FEEDBACK_MS);
            },
            () => "Cannot copy the command. Allow clipboard access and try again.",
          );
        }}
        type="button"
      >
        <span aria-live="polite">{copied() ? "Copied" : "Copy"}</span>
      </button>
      {/* Highlighted with the code theme's roles: the program, its subcommand and the packages. */}
      <code class="sw-install__command">
        <span class="sw-code-function">{entry().program}</span>{" "}
        <span class="sw-code-property">{entry().subcommand}</span>{" "}
        <span class="sw-code-string">{props.packages}</span>
      </code>
      <Show when={props.note}>
        <figcaption class="sw-install__note">{props.note}</figcaption>
      </Show>
      <ActionError error={copy.error} />
    </figure>
  );
}
