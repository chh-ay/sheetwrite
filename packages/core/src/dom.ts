// The one helper the UI builds its DOM with.

/**
 * What {@link h} sets on a new element: the element's own properties
 * (`type`, `hidden`, `tabIndex`, `htmlFor`…), plus `role`, `aria-*` and
 * `data-*` attributes. An `undefined` or `null` value is skipped.
 */
export type DomProps<E extends HTMLElement> = {
  [K in keyof E]?: E[K] extends (...args: never[]) => unknown ? never : E[K] | null;
} & {
  [attribute: `aria-${string}` | `data-${string}`]: string | null | undefined;
  role?: string | null;
};

/**
 * `<tag>` with `props` (a string is its class name) and `children` appended;
 * a string child becomes a text node. A key the element has as a property is
 * set as one, any other key as an attribute.
 */
export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props?: string | DomProps<HTMLElementTagNameMap[K]> | null,
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (typeof props === "string") element.className = props;
  else
    for (const key in props) {
      const value = (props as Record<string, unknown>)[key];
      if (value == null) continue;
      if (key in element) (element as unknown as Record<string, unknown>)[key] = value;
      else element.setAttribute(key, value as string);
    }
  element.append(...children);
  return element;
}
