import { TEXTS } from "#grid/texts";

export interface Question {
  readonly title: string;
  /** Values with their words. The first one is chosen when it opens. */
  readonly choices: Readonly<Record<string, string>>;
}

/** Asks in front of the whole page. `null` when nothing was chosen before the end. */
export function choose(
  { title, choices }: Question,
  beside: HTMLElement,
  end: AbortSignal,
): Promise<string | null> {
  const form = document.createElement("form");
  form.method = "dialog";
  const fields = document.createElement("fieldset");
  const legend = document.createElement("legend");
  legend.textContent = title;
  fields.append(legend);
  for (const [value, words] of Object.entries(choices)) {
    const input = document.createElement("input");
    input.type = "radio";
    input.name = "choice";
    input.value = value;
    input.defaultChecked = fields.childElementCount === 1;
    const label = document.createElement("label");
    label.append(input, words);
    fields.append(label);
  }
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.textContent = TEXTS.questions.cancel;
  const confirm = document.createElement("button");
  confirm.value = "ok";
  confirm.textContent = TEXTS.questions.ok;
  form.append(fields, confirm, cancel);

  const dialog = document.createElement("dialog");
  dialog.className = "sheetwrite-question";
  dialog.ariaLabel = title;
  dialog.append(form);
  const close = (): void => dialog.close();
  cancel.addEventListener("click", close);
  end.addEventListener("abort", close);

  const { promise, resolve } = Promise.withResolvers<string | null>();
  dialog.addEventListener("close", () => {
    const chosen = new FormData(form).get("choice");
    end.removeEventListener("abort", close);
    dialog.remove();
    resolve(dialog.returnValue === "ok" ? String(chosen) : null);
  });
  // Beside the grid and not in it, so that no key or press in it reaches the cells.
  beside.after(dialog);
  dialog.showModal();
  return promise;
}
