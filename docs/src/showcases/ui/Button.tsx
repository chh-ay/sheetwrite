import { type JSX, splitProps } from "solid-js";

import { type ButtonVariant, buttonVariant } from "./button-variant.js";

/** Props of {@link Button}: a native button with the UI system's button variants. */
export type ButtonProps = JSX.ButtonHTMLAttributes<HTMLButtonElement> & {
  readonly variant?: ButtonVariant;
};

/** A showcase control: the product's own button (`sheetwrite-button`, primitives.css). */
export function Button(props: ButtonProps) {
  const [local, rest] = splitProps(props, ["class", "variant", "type"]);
  return (
    <button
      {...rest}
      class={local.class === undefined ? "sheetwrite-button" : `sheetwrite-button ${local.class}`}
      data-variant={buttonVariant(local.variant)}
      type={local.type ?? "button"}
    />
  );
}
