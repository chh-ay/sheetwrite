/**
 * The upgrade checklist's filter (`<Checklist />`, lib/content-components.ts).
 * CSS shows and hides the rows; this counts the rows that show, and
 * remembers what the reader ticked for the next visit to the same guide.
 */

/** The ticked options, by guide: a page path's own key. */
const STORAGE_PREFIX = "sheetwrite-docs:upgrade-audience:";

function stored(key: string): readonly string[] {
  try {
    const value: unknown = JSON.parse(window.localStorage.getItem(key) ?? "[]");
    return Array.isArray(value) ? value.filter((name) => typeof name === "string") : [];
  } catch {
    // Storage off, or a value this version did not write: start with none ticked.
    return [];
  }
}

function store(key: string, names: readonly string[]): void {
  try {
    if (names.length === 0) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, JSON.stringify(names));
  } catch {
    // Storage off: the choice lasts while the page is open.
  }
}

export function installUpgradeFilter(list: HTMLElement): void {
  const options = Array.from(list.querySelectorAll<HTMLInputElement>(".sw-audience__box"));
  const count = list.querySelector<HTMLElement>(".sw-audience__count");
  const rows = Array.from(list.querySelectorAll<HTMLElement>(".sw-checklist__row"));
  const key = `${STORAGE_PREFIX}${window.location.pathname}`;
  const update = () => {
    const ticked = options.filter((option) => option.checked).map((option) => option.value);
    store(key, ticked);
    if (count === null) return;
    if (ticked.length === 0) {
      count.textContent = `All ${rows.length} changes`;
      return;
    }
    const shown = rows.filter((row) => {
      const audiences = row.dataset.for;
      return audiences === undefined || audiences.split(" ").some((name) => ticked.includes(name));
    }).length;
    count.textContent = `${shown} of ${rows.length} apply to you`;
  };
  const remembered = stored(key);
  for (const option of options) {
    if (remembered.includes(option.value)) option.checked = true;
    option.addEventListener("change", update);
  }
  update();
}
