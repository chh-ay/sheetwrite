// What a scene draws on. The build writes a scene's still as SVG text, and the
// browser draws the same scene on live elements, so both come from one description.

type Attributes = Readonly<Record<string, string | number>>;

export interface Shape {
  /** Draws a child on top of the ones before. */
  add(tag: string, attributes?: Attributes, text?: string): Shape;
  set(attributes: Attributes): void;
  setText(text: string): void;
}

/** Where the reader's pointer is, in the scene's own units; null when it rests. */
export type Pointer = { readonly x: number; readonly y: number } | null;

/** The middle of every picture, where the story is. `MARGIN` more is seen on both sides. */
export const MIDDLE = { width: 360, height: 204 } as const;
export const MARGIN = 65;
/** What every picture shows, so all have the same height beside each other. */
export const VIEW = `${-MARGIN} 0 ${MIDDLE.width + 2 * MARGIN} ${MIDDLE.height}`;

export interface Scene {
  /** The moment, in seconds, that stands for the scene when nothing moves. */
  readonly still: number;
  /** Builds the scene and gives the function that draws it at a time in seconds. */
  build(stage: Shape): (time: number, pointer: Pointer) => void;
}

/** A color by day (light theme) and by night (dark theme). */
export const paint = (day: string, night: string): string => `light-dark(${day}, ${night})`;

/** `light-dark()` works in CSS only, so colors are written as style. */
const is_color = (name: string): boolean => name === "fill" || name === "stroke";

const written = (value: string | number): string =>
  typeof value === "number" ? String(Math.round(value * 100) / 100) : value;

class StillShape implements Shape {
  private readonly attributes = new Map<string, string>();
  private readonly children: StillShape[] = [];

  constructor(
    private readonly tag: string,
    private text = "",
  ) {}

  add(tag: string, attributes: Attributes = {}, text?: string): Shape {
    const child = new StillShape(tag, text);
    child.set(attributes);
    this.children.push(child);
    return child;
  }

  set(attributes: Attributes): void {
    for (const [name, value] of Object.entries(attributes))
      this.attributes.set(name, written(value));
  }

  setText(text: string): void {
    this.text = text;
  }

  toString(): string {
    // What is not seen in the still is not worth its bytes.
    if (this.attributes.get("opacity") === "0") return "";

    const colors: string[] = [];
    const others: string[] = [];
    for (const [name, value] of this.attributes) {
      if (is_color(name)) colors.push(`${name}:${value}`);
      else others.push(` ${name}="${value}"`);
    }
    const style = colors.length > 0 ? ` style="${colors.join(";")}"` : "";
    return `<${this.tag}${others.join("")}${style}>${this.text}${this.children.join("")}</${this.tag}>`;
  }
}

class LiveShape implements Shape {
  private readonly shown = new Map<string, string>();
  private text: Text | undefined;

  constructor(readonly element: SVGElement) {}

  add(tag: string, attributes: Attributes = {}, text?: string): Shape {
    const child = new LiveShape(document.createElementNS("http://www.w3.org/2000/svg", tag));
    child.set(attributes);
    if (text !== undefined) child.setText(text);
    this.element.append(child.element);
    return child;
  }

  set(attributes: Attributes): void {
    for (const [name, value] of Object.entries(attributes)) {
      const next = written(value);
      if (this.shown.get(name) === next) continue;
      this.shown.set(name, next);
      if (is_color(name)) this.element.style.setProperty(name, next);
      else this.element.setAttribute(name, next);
    }
  }

  setText(text: string): void {
    // A new text node would have the browser check each `:has()` rule of the page again.
    if (this.text === undefined) {
      this.text = document.createTextNode(text);
      this.element.append(this.text);
    } else if (this.text.data !== text) {
      this.text.data = text;
    }
  }
}

/** A scene's still as SVG text. */
export function stillOf(scene: Scene): string {
  const stage = new StillShape("g");
  scene.build(stage)(scene.still, null);
  return stage.toString();
}

/** Draws `scene` in place of the still inside `svg`. */
export function liveIn(svg: SVGSVGElement, scene: Scene): ReturnType<Scene["build"]> {
  const group = document.createElementNS("http://www.w3.org/2000/svg", "g");
  const draw = scene.build(new LiveShape(group));
  draw(scene.still, null);
  svg.replaceChildren(group);
  return draw;
}
