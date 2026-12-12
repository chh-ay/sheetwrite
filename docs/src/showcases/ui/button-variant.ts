/** A showcase button's variant; quiet is core's ghost. */
export type ButtonVariant = "default" | "primary" | "quiet" | "danger";

/** Core's `data-variant` for a showcase button (`sheetwrite-button`, primitives.css). */
export function buttonVariant(variant: ButtonVariant | undefined): string | undefined {
  return variant === "quiet" ? "ghost" : variant === "default" ? undefined : variant;
}
