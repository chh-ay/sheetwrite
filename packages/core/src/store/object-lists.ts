/**
 * What a `Sheet` shows of the engine's objects. Each object is found by its key, so that
 * many changes one after the other cost no more each. The array that a page reads is made
 * when someone reads it.
 */
import { cellA1 } from "../a1.js";
import { compareCodeUnits } from "../plain-data.js";
import type { CellHyperlink } from "../types/cell.js";
import type { MergeRange } from "../types/coordinates.js";
import type { CellNote, ProtectedRange, Sheet, SpillHolder } from "../types/document.js";
import { mergeArea, type ObjectType } from "./object-changes.js";

const LIST_NAMES = {
  note: "notes",
  merge: "merges",
  link: "hyperlinks",
  protectedRange: "protectedRanges",
  spillHolder: "spillHolders",
} as const satisfies Record<ObjectType, keyof Sheet>;

/** The lists of a `Sheet` that the engine holds. */
export const OBJECT_LISTS: readonly (keyof Sheet)[] = Object.values(LIST_NAMES);

/** An object as a `Sheet` shows it. */
export interface ShownTypes {
  note: CellNote;
  merge: MergeRange;
  link: CellHyperlink;
  protectedRange: ProtectedRange;
  spillHolder: SpillHolder;
}

/** What names an object in an operation. */
const KEYS: { readonly [Type in ObjectType]: (shown: ShownTypes[Type]) => string } = {
  note: ({ addr }) => cellA1(addr.row, addr.col),
  merge: mergeArea,
  link: ({ id }) => id,
  protectedRange: ({ id }) => id,
  spillHolder: ({ row, col }) => cellA1(row, col),
};

export interface ListEntry<Shown> {
  readonly id: string;
  readonly shown: Shown;
  /** Another one with the same key: two spill holders can be on one cell. */
  readonly twin: ListEntry<Shown> | undefined;
}

/** Objects in the engine's order, which is that of their ids. */
export interface ListSource<Shown> {
  readonly shown: Shown[];
  /** Called when an object is first looked up. */
  readonly ids: () => readonly string[];
}

export class ObjectList<Type extends ObjectType> {
  private source: ListSource<ShownTypes[Type]> | undefined;
  /** Once an object was looked up or changed. */
  private entries: Map<string, ListEntry<ShownTypes[Type]>> | undefined;
  private shown: ShownTypes[Type][] | undefined;

  /**
   * `read` is called at most once, when something first asks. `earlier` are the
   * same objects at the places that they had before.
   */
  constructor(
    private readonly type: Type,
    private readonly read: () => ListSource<ShownTypes[Type]>,
    private readonly earlier?: ListSource<ShownTypes[Type]>,
  ) {}

  /** The objects at places that they have or had, without asking the engine. */
  get known(): ListSource<ShownTypes[Type]> | undefined {
    if (this.entries === undefined) return this.source ?? this.earlier;

    const ids = this.sorted().map(({ id }) => id);

    return { shown: this.array(), ids: () => ids };
  }

  /** The number of different keys. */
  get size(): number {
    return this.by_key().size;
  }

  /** To call before the engine changes: a list that is read later has the change already. */
  load(): void {
    this.by_key();
  }

  find(key: string): ListEntry<ShownTypes[Type]> | undefined {
    return this.by_key().get(key);
  }

  /** Adds an object, or puts it in the place of the one with its id and key. */
  set(id: string, shown: ShownTypes[Type]): void {
    const key = KEYS[this.type](shown);
    const there = this.find(key);
    this.by_key().set(key, { id, shown, twin: there?.id === id ? there.twin : there });
    this.shown = undefined;
  }

  /** Twins go together. */
  delete(key: string): void {
    this.by_key().delete(key);
    this.shown = undefined;
  }

  array(): ShownTypes[Type][] {
    this.shown ??=
      this.entries === undefined ? this.loaded().shown : this.sorted().map(({ shown }) => shown);

    return this.shown;
  }

  private loaded(): ListSource<ShownTypes[Type]> {
    this.source ??= this.read();

    return this.source;
  }

  private by_key(): Map<string, ListEntry<ShownTypes[Type]>> {
    if (this.entries === undefined) {
      const { shown, ids } = this.loaded();
      const all_ids = ids();
      const entries = new Map<string, ListEntry<ShownTypes[Type]>>();
      shown.forEach((one, position) => {
        const key = KEYS[this.type](one);
        entries.set(key, { id: all_ids[position]!, shown: one, twin: entries.get(key) });
      });
      this.entries = entries;
    }

    return this.entries;
  }

  private sorted(): ListEntry<ShownTypes[Type]>[] {
    const all: ListEntry<ShownTypes[Type]>[] = [];
    for (const entry of this.by_key().values()) {
      for (const one of withTwins(entry)) all.push(one);
    }

    return all.sort((one, other) => compareCodeUnits(one.id, other.id));
  }
}

export function* withTwins<Shown>(
  entry: ListEntry<Shown> | undefined,
): Generator<ListEntry<Shown>, void> {
  for (let one = entry; one; one = one.twin) yield one;
}

type SheetLists = { [Type in ObjectType]?: ObjectList<Type> };

const LISTS = new WeakMap<Sheet, SheetLists>();

/** Makes `list` what the sheet shows of its type. */
export function showList<Type extends ObjectType>(
  sheet: Sheet,
  type: Type,
  list: ObjectList<Type>,
): void {
  const lists: SheetLists = LISTS.get(sheet) ?? {};
  if (lists[type] === (list as unknown)) return;

  (lists as Record<ObjectType, unknown>)[type] = list;
  LISTS.set(sheet, lists);

  Object.defineProperty(sheet, LIST_NAMES[type], {
    configurable: true,
    enumerable: true,
    get: () => list.array(),
  });
}

/** Empty when the engine never had an object of this type on the sheet. */
export function listOf<Type extends ObjectType>(sheet: Sheet, type: Type): ObjectList<Type> {
  const list = LISTS.get(sheet)?.[type] as ObjectList<Type> | undefined;

  return list ?? new ObjectList<Type>(type, () => ({ shown: [], ids: () => [] }));
}

/** The object that an operation names by `key`: a cell, a merged area or an id. */
export function shownObject<Type extends ObjectType>(
  sheet: Sheet | null | undefined,
  type: Type,
  key: string,
): ShownTypes[Type] | undefined {
  return sheet ? listOf(sheet, type).find(key)?.shown : undefined;
}
