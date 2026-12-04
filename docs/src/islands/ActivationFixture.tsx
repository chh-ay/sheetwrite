import { createSignal, Match, onMount, Switch } from "solid-js";

import { Select } from "../components/Select.js";

/** The control a fixture island holds, as the first thing a reader uses on it. */
export type ActivationControl = "button" | "link" | "checkbox" | "text" | "select";

/** The select fixture's options, in the order its list shows them. */
const CHOICES = [
  { label: "First", value: "first" },
  { label: "Second", value: "second" },
  { label: "Third", value: "third" },
] as const;

/**
 * One control in an interaction island, for test/browser/island-activation.spec.ts:
 * its output shows that the island's code saw the reader's first input.
 */
export function ActivationFixture(props: {
  readonly control: ActivationControl;
  /** Names the fixture in its output's test id. */
  readonly name: string;
}) {
  let field: HTMLInputElement | undefined;
  const [presses, set_presses] = createSignal(0);
  const [checked, set_checked] = createSignal(false);
  const [text, set_text] = createSignal("");
  const [choice, set_choice] = createSignal<string>(CHOICES[0].value);
  // Text typed before the island hydrated is in the field already.
  onMount(() => set_text(field?.value ?? ""));
  return (
    <div class="sw-activation-fixture" data-control={props.control}>
      <Switch>
        <Match when={props.control === "button"}>
          <button onClick={() => set_presses((count) => count + 1)} type="button">
            Press
          </button>
        </Match>
        <Match when={props.control === "link"}>
          <a href="#followed" onClick={() => set_presses((count) => count + 1)}>
            Follow
          </a>
        </Match>
        <Match when={props.control === "checkbox"}>
          <label>
            <input
              checked={checked()}
              onChange={(event) => set_checked(event.currentTarget.checked)}
              type="checkbox"
            />
            Check
          </label>
        </Match>
        <Match when={props.control === "text"}>
          <input
            aria-label="Type"
            onInput={(event) => set_text(event.currentTarget.value)}
            ref={(element) => {
              field = element;
            }}
            type="text"
          />
        </Match>
        <Match when={props.control === "select"}>
          <Select
            id={`activation-${props.name}`}
            label="Choice"
            onChange={set_choice}
            options={CHOICES}
            value={choice()}
          />
        </Match>
      </Switch>
      <output data-testid={`activation-${props.name}`}>
        {props.control === "checkbox"
          ? `checked: ${checked()}`
          : props.control === "text"
            ? `text: ${text()}`
            : props.control === "select"
              ? `chosen: ${choice()}`
              : `presses: ${presses()}`}
      </output>
    </div>
  );
}
