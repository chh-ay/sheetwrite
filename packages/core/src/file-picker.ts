import { h } from "./dom.js";
import type { Scope } from "./scope.js";

/** Which files a command asks for. */
export interface FileKind {
  /** The command's name, which the picker carries for assistive technology. */
  readonly label: string;

  /** The input's `accept`: endings and media types. */
  readonly accept: string;
}

/**
 * The file the user picks in the browser's own picker, or `null` when they
 * cancel or `run` closes first.
 */
export function pickFile(host: HTMLElement, kind: FileKind, run: Scope): Promise<File | null> {
  const selected = Promise.withResolvers<File | null>();
  const picker = h("input", {
    type: "file",
    accept: kind.accept,
    "aria-label": kind.label,
    hidden: true,
  });

  host.append(picker);
  run.add(() => {
    picker.remove();
    selected.resolve(null);
  });

  const listening = { once: true, signal: run.signal };
  picker.addEventListener(
    "change",
    () => selected.resolve(picker.files?.item(0) ?? null),
    listening,
  );
  picker.addEventListener("cancel", () => selected.resolve(null), listening);
  picker.click();

  return selected.promise;
}
