import type { SortKey } from "../types/document.js";

/** Sort keys in the flat form the engine's `sortRowsMulti` takes. */
export interface SortKeyArguments {
  readonly cols: Uint32Array;
  /** 1 sorts a key ascending, 0 descending. */
  readonly ascending: Uint8Array;
  /** How many of `list_entries` each key's custom list takes; 0 for none. */
  readonly list_lengths: Uint32Array;
  /** The entries of every key's custom list, key after key. */
  readonly list_entries: string[];
}

/** `keys` as `sortRowsMulti` arguments, so the range sort and the view sort encode them alike. */
export function sortKeyArguments(keys: readonly SortKey[]): SortKeyArguments {
  const cols = new Uint32Array(keys.length);
  const ascending = new Uint8Array(keys.length);
  const list_lengths = new Uint32Array(keys.length);
  const list_entries: string[] = [];

  for (const [index, key] of keys.entries()) {
    cols[index] = key.col;
    ascending[index] = key.ascending ? 1 : 0;
    const list = key.customList ?? [];
    list_lengths[index] = list.length;
    list_entries.push(...list);
  }
  return { cols, ascending, list_lengths, list_entries };
}
