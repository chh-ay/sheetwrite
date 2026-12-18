/**
 * Upserts by id for one transaction that may change the same list many
 * times. The first upsert copies the list and indexes its ids; later ones
 * change that copy in place, so a transaction that sets 600 protected ranges
 * copies the list once instead of 600 times. A list that a finished
 * transaction left on a sheet is never changed again, only replaced, which
 * caches keyed by a list rely on; a copy made here is new to this transaction,
 * so no cache or undo step holds it before the transaction ends.
 */
export class ListDrafts {
  /** The position of every id in each draft, by draft. */
  private readonly positions = new Map<readonly unknown[], Map<string, number>>();

  /**
   * `list` with `item` in place of the entry with its id, or appended; null
   * when an append would pass `maxEntries`.
   */
  upsert<T extends { readonly id: string }>(list: readonly T[], item: T): T[];
  upsert<T extends { readonly id: string }>(
    list: readonly T[],
    item: T,
    maxEntries: number,
  ): T[] | null;
  upsert<T extends { readonly id: string }>(
    list: readonly T[],
    item: T,
    maxEntries = Number.POSITIVE_INFINITY,
  ): T[] | null {
    let positions = this.positions.get(list);
    const is_draft = positions !== undefined;
    if (!positions) {
      positions = new Map();
      for (let index = list.length - 1; index >= 0; index--) positions.set(list[index]!.id, index);
    }
    const at = positions.get(item.id);
    if (at === undefined && list.length >= maxEntries) return null;

    // A draft is this transaction's own array, which it may change.
    const draft = is_draft ? (list as T[]) : list.slice();
    if (!is_draft) this.positions.set(draft, positions);
    if (at === undefined) {
      positions.set(item.id, draft.length);
      draft.push(item);
    } else {
      draft[at] = item;
    }
    return draft;
  }
}
