import type { Grid } from "@sheetwrite/core";

/** Chooses `file` in the picker File > Open shows. `opened` settles as the open does. */
export async function chooseFile(
  grid: Grid,
  host: HTMLElement,
  file: File,
): Promise<{ readonly opened: Promise<void> }> {
  const shown = Promise.withResolvers<HTMLInputElement>();
  const observer = new MutationObserver(() => {
    const added = host.querySelector('input[type="file"]');
    if (added instanceof HTMLInputElement) shown.resolve(added);
  });
  observer.observe(host, { childList: true, subtree: true });

  const opened = Promise.resolve(grid.actions.importXlsx());
  const picker = await shown.promise;
  observer.disconnect();
  Object.defineProperty(picker, "files", { value: { item: () => file } });
  picker.dispatchEvent(new Event("change"));
  return { opened };
}

export async function openFile(grid: Grid, host: HTMLElement, file: File): Promise<void> {
  const { opened } = await chooseFile(grid, host, file);
  await opened;
}
