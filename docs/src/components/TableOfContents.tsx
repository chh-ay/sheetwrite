import { MIN_OUTLINE_ENTRIES, type OutlineItem } from "@docs/lib/outline.js";
import { For, Show } from "solid-js";

/*
 * The page outline. The build collects it from the page's headings
 * (lib/outline.ts); it renders as static markup, and lib/shell.ts marks the
 * section being read and hides entries whose headings the symbol filter hides.
 */

/** The outline's links, for the column beside the text and for the formula bar. */
export function OutlineLinks(props: { readonly items: readonly OutlineItem[] }) {
  return (
    <ul>
      <For each={props.items}>
        {(item) => (
          <li data-depth={item.depth}>
            <a href={`#${item.id}`}>{item.label}</a>
          </li>
        )}
      </For>
    </ul>
  );
}

/**
 * The outline beside the text, where there is room; the formula bar opens it
 * at every width.
 */
export function TableOfContents(props: { readonly items: readonly OutlineItem[] }) {
  return (
    <Show when={props.items.length >= MIN_OUTLINE_ENTRIES}>
      <nav aria-label="On this page" class="sw-toc" data-pagefind-ignore>
        <span class="sw-toc__label">On this page</span>
        <OutlineLinks items={props.items} />
      </nav>
    </Show>
  );
}
