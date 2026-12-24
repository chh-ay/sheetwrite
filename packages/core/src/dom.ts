// The two helpers the UI builds its DOM with: h for HTML, s for SVG.

/** `A` when `X` and `Y` are the same type, readonly modifiers included; else `B`. */
type IfEquals<X, Y, A, B = never> =
  (<T>() => T extends X ? 1 : 2) extends <T>() => T extends Y ? 1 : 2 ? A : B;

/** `K` when `T[K]` can be assigned: `K` is neither readonly nor a method. */
type IfWritable<T, K extends keyof T> = T[K] extends (...args: never[]) => unknown
  ? never
  : IfEquals<{ [Q in K]: T[K] }, { -readonly [Q in K]: T[K] }, K>;

/**
 * The keys of `T` an assignment can set, by name only: an index signature,
 * such as a form's `[name: string]: any`, would admit every key.
 */
type WritableKeys<T> = keyof {
  [K in keyof T as string extends K ? never : number extends K ? never : IfWritable<T, K>]: 0;
};

/**
 * Element properties h never sets. `on…` handlers go through `on`, the class
 * through `class`, the style through the typed `style`. `classList`, `style`,
 * `relList` and `part` are forwarding accessors: a string assigned to one
 * replaces the whole list. `innerHTML` and `outerHTML` parse markup.
 */
type UnsetKeys =
  | `on${string}`
  | "className"
  | "classList"
  | "style"
  | "relList"
  | "part"
  | "innerHTML"
  | "outerHTML";

/** A child h or s appends: false, null and undefined are skipped. */
export type DomChild = Node | string | number | false | null | undefined;

/** A class name, or a list of them whose false, null and undefined entries are skipped. */
type DomClass = string | readonly (string | false | null | undefined)[];

/** The CSS properties a style object can set: the declaration's writable string keys. */
type StyleKey = Exclude<
  Extract<WritableKeys<CSSStyleDeclaration>, string>,
  "cssText" | "cssFloat" | "length" | "parentRule"
>;

/**
 * An element's inline style: camelCase CSS properties, and custom properties
 * as `"--name"`. A null or undefined value is skipped.
 */
type DomStyle = { [K in StyleKey]?: string | null } & {
  [property: `--${string}`]: string | null | undefined;
};

/** Listeners by event type, typed by the element's event map. */
type DomListeners<M> = { [T in keyof M]?: (event: M[T]) => void };

/** What h and s set on any element: a class, a style, listeners, role, `aria-*` and `data-*`. */
type CommonProps<M> = {
  class?: DomClass | null;
  style?: DomStyle | null;
  on?: DomListeners<M> | null;
  role?: string | null;
} & { [attribute: `aria-${string}` | `data-${string}`]: string | null | undefined };

/**
 * What {@link h} sets on a new element: its own writable properties (`type`,
 * `hidden`, `tabIndex`, `htmlFor`…), plus the common props. A null or
 * undefined value is skipped.
 */
export type DomProps<E extends HTMLElement> = {
  [K in Exclude<WritableKeys<E>, UnsetKeys>]?: E[K] | null;
} & CommonProps<HTMLElementEventMap>;

/** The SVG attributes the chrome draws with. */
type SvgAttribute =
  | "cx"
  | "cy"
  | "d"
  | "dominant-baseline"
  | "fill"
  | "focusable"
  | "height"
  | "points"
  | "r"
  | "rx"
  | "stroke"
  | "stroke-linecap"
  | "stroke-linejoin"
  | "stroke-width"
  | "text-anchor"
  | "transform"
  | "viewBox"
  | "width"
  | "x"
  | "x1"
  | "x2"
  | "y"
  | "y1"
  | "y2";

/** What {@link s} sets on a new SVG element: its attributes and the common props. */
export type SvgProps = {
  [A in SvgAttribute]?: string | number | null;
} & CommonProps<SVGElementEventMap>;

const SVG_NAMESPACE = "http://www.w3.org/2000/svg";

/** The char code of the hyphen that `aria-` and `data-` put at index 4. */
const HYPHEN = 45;

/**
 * `<tag>` with `props` (a string is its class name) and `children` appended;
 * a string or number child becomes a text node.
 */
export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props?: string | DomProps<HTMLElementTagNameMap[K]> | null,
  ...children: DomChild[]
): HTMLElementTagNameMap[K] {
  const element = document.createElement(tag);
  if (typeof props === "string") element.className = props;
  else if (props != null) set_props(element, props, true);
  append_children(element, children);
  return element;
}

/**
 * The SVG `<tag>` with `props` (a string is its class) and `children`
 * appended. Every key but `class`, `style` and `on` is an attribute.
 */
export function s<K extends keyof SVGElementTagNameMap>(
  tag: K,
  props?: string | SvgProps | null,
  ...children: DomChild[]
): SVGElementTagNameMap[K] {
  const element = document.createElementNS(SVG_NAMESPACE, tag);
  if (typeof props === "string") element.setAttribute("class", props);
  else if (props != null) set_props(element, props, false);
  append_children(element, children);
  return element;
}

/**
 * Sets each prop by its key alone, without asking the element whether it has
 * the key as a property: `class`, `style` and `on` are special, `role`,
 * `aria-*` and `data-*` (the only keys with a hyphen at index 4) are
 * attributes, and any other key is a property on HTML and an attribute on SVG.
 */
function set_props(
  element: HTMLElement | SVGElement,
  props: CommonProps<object>,
  is_html: boolean,
): void {
  // The props' type admits only its own keys, each with its own value type.
  const values = props as Readonly<Record<string, unknown>>;
  for (const key in values) {
    const value = values[key];
    if (value == null) continue;
    if (key === "class") set_class(element, props.class, is_html);
    else if (key === "style") set_style(element, props.style);
    else if (key === "on") add_listeners(element, props.on);
    else if (!is_html || key === "role" || key.charCodeAt(4) === HYPHEN)
      element.setAttribute(key, String(value));
    // An HTML element's key is one of its own writable properties.
    else (element as unknown as Record<string, unknown>)[key] = value;
  }
}

/** An HTML element takes the class through `className`; an SVG one's is an animated value. */
function set_class(
  element: HTMLElement | SVGElement,
  value: DomClass | null | undefined,
  is_html: boolean,
): void {
  if (value == null) return;
  const name = typeof value === "string" ? value : value.filter(Boolean).join(" ");
  if (is_html) (element as HTMLElement).className = name;
  else element.setAttribute("class", name);
}

function set_style(element: HTMLElement | SVGElement, style: DomStyle | null | undefined): void {
  for (const property in style) {
    const value = style[property as StyleKey];
    if (value == null) continue;
    if (property.startsWith("--")) element.style.setProperty(property, value);
    else element.style[property as StyleKey] = value;
  }
}

function add_listeners(
  element: HTMLElement | SVGElement,
  listeners: DomListeners<object> | null | undefined,
): void {
  // Each listener takes its own type's event, which the listeners' type checked.
  const by_type = listeners as Readonly<Record<string, EventListener | undefined>>;
  for (const type in by_type) {
    const listener = by_type[type];
    if (listener != null) element.addEventListener(type, listener);
  }
}

/** Appends without spreading: one string child is the text content. */
function append_children(element: HTMLElement | SVGElement, children: DomChild[]): void {
  if (children.length === 1) {
    const only = children[0];
    if (typeof only === "string") element.textContent = only;
    else if (typeof only === "number") element.textContent = String(only);
    else if (only != null && only !== false) element.appendChild(only);
    return;
  }

  for (let index = 0; index < children.length; index++) {
    const child = children[index];
    if (child == null || child === false) continue;
    if (typeof child === "object") element.appendChild(child);
    else element.appendChild(document.createTextNode(String(child)));
  }
}

/** A wheel's line, as browsers count `DOM_DELTA_LINE`, in CSS pixels. */
const WHEEL_LINE_PX = 16;

/** CSS pixels in one unit of the wheel's deltas, which may count pixels, lines or pages of `page_px`. */
export function wheelScale(event: WheelEvent, page_px: number): number {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) return WHEEL_LINE_PX;
  return event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? page_px : 1;
}
