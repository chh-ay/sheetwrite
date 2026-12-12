/** @jsxImportSource react */
import { Button } from "@base-ui/react/button";
import type { ComponentProps } from "react";

import { type ButtonVariant, buttonVariant } from "./button-variant.js";

/** Props of {@link DemoButton}: a Base UI button with the UI system's button variants. */
export type DemoButtonProps = ComponentProps<typeof Button> & {
  variant?: ButtonVariant;
};

/** A showcase control: the product's own button (`sheetwrite-button`, primitives.css). */
export function DemoButton({ className = "", variant = "default", ...props }: DemoButtonProps) {
  return (
    <Button
      {...props}
      className={`sheetwrite-button ${className}`.trim()}
      data-variant={buttonVariant(variant)}
    />
  );
}
