import { createEffect, createSignal, createUniqueId, Show } from "solid-js";
import { isServer } from "solid-js/web";

/*
 * A formula family's filter. The family's table is static page markup beside
 * it (islands/content.tsx renders both); this island only hides and counts the
 * table's rows.
 */

/** The id of a family's table element, which the filter reads its rows from. */
export function formulaTableId(family: string): string {
  return `formula-table-${family}`;
}

/** The find field and the match count over the family's table. */
export function FormulaFilter(props: {
  readonly family: string;
  /** The table's function count, so the server markup shows the count hydration keeps. */
  readonly total: number;
}) {
  const id = createUniqueId();
  // The island hydrates when the reader first uses it (islands/content.tsx), so
  // they may have typed into the server-rendered field already; keep that text.
  const typed = isServer
    ? ""
    : ((document.getElementById(`${id}-search`) as HTMLInputElement | null)?.value ?? "");
  const [query, set_query] = createSignal(typed);
  const [count, set_count] = createSignal(props.total);

  createEffect(() => {
    const needle = query().trim().toLowerCase();
    const table = document.getElementById(formulaTableId(props.family));
    let visible = 0;
    for (const family of table?.querySelectorAll<HTMLElement>(".sw-formula-family") ?? []) {
      let family_count = 0;
      for (const row of family.querySelectorAll<HTMLElement>("[data-formula-name]")) {
        const matches = (row.dataset.formulaName ?? "").toLowerCase().includes(needle);
        row.hidden = !matches;
        if (matches) family_count++;
      }
      family.hidden = family_count === 0;
      visible += family_count;
    }
    set_count(visible);
  });

  return (
    <>
      <div class="sw-formula-filter">
        <label for={`${id}-search`}>
          Find a function
          <input
            id={`${id}-search`}
            onInput={(event) => set_query(event.currentTarget.value)}
            placeholder="Name or alias, e.g. SUM"
            type="search"
            value={query()}
          />
        </label>
        <p role="status">{`${count()} functions`}</p>
      </div>
      <Show when={count() === 0}>
        <p>No functions match. Try another name.</p>
      </Show>
    </>
  );
}
