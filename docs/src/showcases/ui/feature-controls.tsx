import { type JSX, splitProps } from "solid-js";

import { Icon, type IconName } from "../../components/Icon.js";
import { Button, type ButtonProps } from "./Button.js";

/** A full-width side-panel button with a leading icon. Styles: styles/feature-showcases.css. */
export function ControlButton(props: ButtonProps & { readonly icon: IconName }) {
  const [local, rest] = splitProps(props, ["icon", "children", "class"]);
  return (
    <Button class={["sw-feature-button", local.class].filter(Boolean).join(" ")} {...rest}>
      <Icon name={local.icon} />
      <span>{local.children}</span>
    </Button>
  );
}

/** A stack of {@link ControlButton}s. */
export function ControlActions(props: { readonly children: JSX.Element }) {
  return <div class="sw-feature-actions">{props.children}</div>;
}

/** The live grid of a showcase. */
export function DemoGrid(props: {
  readonly host: (element: HTMLElement) => void;
  readonly label: string;
  readonly testId: string;
}) {
  return (
    <div
      aria-label={props.label}
      class="sw-showcase__grid sw-feature-grid"
      data-testid={props.testId}
      ref={props.host}
      role="group"
    />
  );
}
