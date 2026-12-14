import { ICON_SPRITE_PATH } from "../icons/icon-href.js";
import type { IconName } from "../icons/icon-names.js";
import { element, type HastNode } from "./build-hast.js";
import { type GlyphName, glyphMarkup, isGlyphName } from "./glyphs.js";
import { captionParts, SHORT_CODE_CLASS, SHORT_CODE_LENGTH } from "./inline-code.js";
import {
  LATEST_RELEASE,
  RELEASES,
  RELEASES_HREF,
  releaseContext,
  releaseDate,
  releaseHref,
} from "./releases.js";

/**
 * Content components for MDX pages: Steps,
 * Card and CardGroup, Related, Note, Tip, Warning, Info, Check, Danger and
 * Excel, Tabs and CodeGroup, Accordion, Frame, Badge, Tooltip and Update,
 * a release's Highlights, an upgrade guide's Checklist, Change and Why,
 * plus the figure kit's Screenshot, Diagram, Annotated and Compare.
 *
 * Pages write them as JSX. This rehype plugin turns each into static HTML at
 * build time, so a page carries its markup and no component code. Tabs and
 * CodeGroup switch panels, so they stay components; the plugin imports them
 * only into the pages that use them.
 */

/** A hast node as MDX hands it to rehype: elements, text and JSX elements. */
interface ContentNode extends HastNode {
  name?: string;
  attributes?: JsxAttribute[];
  data?: Record<string, unknown>;
  children?: ContentNode[];
}

/** One attribute of a JSX element: a string, a `{expression}` or a bare name. */
interface JsxAttribute {
  type: string;
  name: string;
  value?: string | { type: string; value: string } | null;
}

/** Every component and the props it reads; the Markdown export maps the same names. */
export const CONTENT_COMPONENTS = {
  Steps: [],
  Step: ["title", "id", "titleSize"],
  CardGroup: ["cols"],
  Card: ["title", "href", "icon", "illustration", "screenshot", "alt", "size", "cta"],
  Note: ["title"],
  Tip: ["title"],
  Warning: ["title"],
  Info: ["title"],
  Check: ["title"],
  Danger: ["title"],
  Excel: ["title", "glyph"],
  Tabs: ["sync"],
  Tab: ["title"],
  CodeGroup: ["sync"],
  AccordionGroup: [],
  Accordion: ["title", "description", "defaultOpen", "id"],
  Frame: ["caption", "tabletCaption", "phoneCaption", "hint"],
  Screenshot: ["name", "alt", "size", "tablet", "tabletAlt", "phone", "phoneAlt"],
  Diagram: ["name", "alt", "caption", "width", "height"],
  Annotated: ["name", "alt", "size", "caption", "points"],
  Compare: ["before", "after"],
  Badge: ["color", "size"],
  Tooltip: ["tip", "headline", "href"],
  Update: ["version", "tags"],
  LiveGrid: ["name", "height", "label", "caption"],
  Related: ["pages"],
  Highlights: ["pictures"],
  Change: ["title", "id", "who", "for", "search"],
  Why: [],
  Checklist: [],
} as const satisfies Record<string, readonly string[]>;

type ComponentName = keyof typeof CONTENT_COMPONENTS;

/** A callout tone: the class tone, the default title and the sprite icon. */
interface CalloutTone {
  readonly tone: string;
  readonly title: string;
  readonly icon: IconName;
}

/** The callouts, by component name; Markdown alerts (`> [!NOTE]`) map onto the same set. */
export const CALLOUTS = {
  Note: { tone: "note", title: "Note", icon: "info" },
  Info: { tone: "note", title: "Info", icon: "info" },
  Tip: { tone: "tip", title: "Tip", icon: "tip" },
  Check: { tone: "tip", title: "Done", icon: "check" },
  Warning: { tone: "warning", title: "Warning", icon: "warning" },
  Danger: { tone: "danger", title: "Caution", icon: "danger" },
  /** Where Sheetwrite does what Excel does, so a reader who knows Excel knows this too. */
  Excel: { tone: "excel", title: "As in Excel", icon: "sheet" },
} as const satisfies Record<string, CalloutTone>;

/** Badge colours, each mapped to a design-system tone. */
const BADGE_TONES: Readonly<Record<string, string>> = {
  green: "accent",
  blue: "info",
  yellow: "warning",
  red: "danger",
  violet: "violet",
  gray: "neutral",
};

/** Screenshot sizes: the capture viewport of each, in CSS pixels. */
export const SHOT_SIZES = {
  app: { width: 1200, height: 720 },
  panel: { width: 720, height: 480 },
  wide: { width: 1200, height: 480 },
  card: { width: 640, height: 400 },
  /** A dashboard's full layout, cropped to its items: the whole chart and pivot show. */
  dashboard: { width: 720, height: 520 },
  /** A dashboard's lower row (the PivotChart and the pivot), cropped to those items. */
  dashboardRow: { width: 720, height: 352 },
  /** The tablet layout of a dashboard, cropped to its items: shown near its own width. */
  tablet: { width: 560, height: 632 },
  /** The phone layout of a dashboard, cropped to its items: shown near its own width. */
  phone: { width: 320, height: 800 },
  /** A section page's opening capture, cropped for tablets: shown near its own width. */
  sectionTablet: { width: 560, height: 360 },
  /** A section page's opening capture, cropped for phones: shown near its own width. */
  sectionPhone: { width: 320, height: 320 },
  /** A card's crop of one panel or control, 2:1 like the card's frame: shown near its own width. */
  highlight: { width: 400, height: 200 },
} as const;

export type ShotSize = keyof typeof SHOT_SIZES;

/** Where the capture script writes screenshots, and the URL of one capture. */
export const SHOTS_PATH = "/figures/shots/";
export function shotUrl(name: string, theme: "light" | "dark", scale: 1 | 2): string {
  return `${SHOTS_PATH}${name}-${theme}-${scale}x.avif`;
}

/** Where diagram and illustration SVG files live. */
export const DIAGRAMS_PATH = "/figures/diagrams/";
export const ILLUSTRATIONS_PATH = "/figures/illustrations/";

const text = (value: string): ContentNode => ({ type: "text", value });

/**
 * A caption's nodes: its runs between backticks become inline code. Shot
 * captions are placed after the pipeline marks short inline code, so short
 * code gets its class here.
 */
function caption_nodes(caption: string): ContentNode[] {
  return captionParts(caption).map((part) =>
    part.isCode
      ? element(
        "code",
        [text(part.text)],
        part.text.length <= SHORT_CODE_LENGTH ? { className: [SHORT_CODE_CLASS] } : {},
      )
      : text(part.text),
  );
}

function attribute(node: ContentNode, name: string): string | undefined {
  const found = node.attributes?.find((item) => item.name === name);
  if (found === undefined) return undefined;
  if (found.value === null || found.value === undefined) return "true";
  if (typeof found.value === "string") return found.value;
  // A `{"…"}` string expression, for text a quoted attribute cannot hold.
  const expression = found.value.value.trim();
  return expression.startsWith('"') ? (JSON.parse(expression) as string) : expression;
}

function required(node: ContentNode, name: string): string {
  const value = attribute(node, name);
  if (value === undefined || value === "") {
    throw new Error(`<${node.name}> needs a "${name}" attribute`);
  }
  return value;
}

/** A `{["a", "b"]}` list attribute, or a comma-separated string. */
function list_attribute(node: ContentNode, name: string): string[] {
  const value = attribute(node, name);
  if (value === undefined) return [];
  if (value.startsWith("[")) return JSON.parse(value) as string[];
  return value
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
}

/** A sprite icon: a reference to its symbol in the site's sprite file. */
export function spriteIcon(name: string, size: "sm" | "md" | "lg" = "sm"): ContentNode {
  return element("svg", [element("use", [], { href: `${ICON_SPRITE_PATH}#${name}` })], {
    className: ["sw-icon"],
    dataSize: size,
    ariaHidden: "true",
    focusable: "false",
  });
}

/** A product glyph (lib/glyphs.ts) as static HTML, decorative like `spriteIcon`. */
export function glyphElement(name: GlyphName): ContentNode {
  const markup = glyphMarkup(name);
  if (markup.kind === "sprite") {
    return element("svg", [element("use", [], { href: markup.href })], {
      className: ["sw-glyph"],
      ariaHidden: "true",
      focusable: "false",
    });
  }
  return element("span", [], { className: ["sw-glyph"], ariaHidden: "true", style: markup.style });
}

/** The anchor of a heading or entry, as rehype-slug would make it. */
export function anchorOf(value: string): string {
  return value
    .toLowerCase()
    .replace(/[^\p{Letter}\p{Number}\s-]/gu, "")
    .trim()
    .replace(/\s+/g, "-");
}

/**
 * A static callout: the tone's icon in a gutter, like a row header, beside
 * the tone's name and the body, with a title line only when the page gives
 * one. The tone's name labels it for assistive technology. A `glyph`, the
 * command an As in Excel note is about, stands in the gutter for the icon.
 */
export function callout(
  tone: CalloutTone,
  body: HastNode[],
  options: { readonly title?: string; readonly glyph?: GlyphName } = {},
): HastNode {
  const { title, glyph } = options;
  // A core glyph is a mask, which would clip a frame of its own: its cell frames it.
  const mark =
    glyph === undefined
      ? spriteIcon(tone.icon, "md")
      : element("span", [glyphElement(glyph)], { className: ["sw-callout__cell"] });
  return element(
    "aside",
    [
      element("span", [mark], { className: ["sw-callout__gutter"] }),
      element(
        "div",
        [
          element("p", [text(tone.title)], { className: ["sw-callout__tone"], ariaHidden: "true" }),
          ...(title === undefined
            ? []
            : [element("p", [text(title)], { className: ["sw-callout__title"] })]),
          ...body,
        ],
        { className: ["sw-callout__body"] },
      ),
    ],
    { className: ["sw-callout"], dataTone: tone.tone, ariaLabel: title ?? tone.title },
  );
}

/** `<Excel glyph>`: the glyph of the command the note is about. Other callouts keep their icon. */
function callout_glyph(node: ContentNode): GlyphName | undefined {
  const name = attribute(node, "glyph");
  if (name === undefined) return undefined;
  if (node.name !== "Excel") throw new Error(`<${node.name}> takes no glyph; only <Excel> does`);
  if (!isGlyphName(name))
    throw new Error(`<Excel glyph="${name}"> is not a glyph in lib/glyphs.ts`);
  return name;
}

function steps(node: ContentNode): ContentNode {
  const items = (node.children ?? []).filter((child) => child.name === "Step");
  return element("ol", items.map(step), { className: ["sw-steps"] });
}

function step(node: ContentNode): ContentNode {
  const title = required(node, "title");
  const level = attribute(node, "titleSize") === "h2" ? "h2" : "h3";
  const id = attribute(node, "id");
  return element(
    "li",
    [
      element(level, [text(title)], { className: ["sw-step__title"], ...(id ? { id } : {}) }),
      element("div", node.children ?? [], { className: ["sw-step__body"] }),
    ],
    { className: ["sw-step"] },
  );
}

function card_group(node: ContentNode): ContentNode {
  const cols = Number(attribute(node, "cols") ?? "2");
  if (![1, 2, 3, 4].includes(cols)) throw new Error("<CardGroup cols> is 1, 2, 3 or 4");
  return element("div", node.children ?? [], {
    className: ["sw-card-group"],
    dataCols: String(cols),
  });
}

function card(node: ContentNode): ContentNode {
  return docCard({
    title: required(node, "title"),
    href: attribute(node, "href"),
    icon: attribute(node, "icon"),
    illustration: attribute(node, "illustration"),
    screenshot:
      attribute(node, "screenshot") === undefined
        ? undefined
        : {
          name: required(node, "screenshot"),
          alt: required(node, "alt"),
          size: (attribute(node, "size") ?? "app") as ShotSize,
        },
    cta: attribute(node, "cta"),
    body: node.children ?? [],
  });
}

/** What one card shows: `<Card>` on a page, or a page in a section's card grid. */
export interface DocCard {
  title: string;
  body: HastNode[];
  href?: string;
  /** A sprite icon above the title. */
  icon?: string;
  /** An illustration in public/figures/illustrations, across the top; replaces the icon. */
  illustration?: string;
  /** A capture from the screenshot script, across the top; replaces the icon. */
  screenshot?: { name: string; alt: string; size: ShotSize };
  /** The link text at the foot of a linked card. */
  cta?: string;
  /** A label beside the title, such as a New badge. */
  badge?: HastNode;
}

/** What a card shows above its title: a screenshot, an illustration, an icon or nothing. */
function card_art(
  icon: string | undefined,
  illustration: string | undefined,
  screenshot: DocCard["screenshot"],
): HastNode[] {
  if (screenshot !== undefined) {
    const shots = themed_shots(screenshot.name, screenshot.alt, screenshot.size, CARD_SHOT_SIZES);
    return [{ ...shots, properties: { className: ["sw-shots", "sw-card__shot"] } }];
  }
  if (illustration !== undefined) {
    return [
      element(
        "svg",
        [element("use", [], { href: `${ILLUSTRATIONS_PATH}${illustration}.svg#art` })],
        {
          className: ["sw-card__art"],
          viewBox: "0 0 320 160",
          ariaHidden: "true",
          focusable: "false",
        },
      ),
    ];
  }
  return icon === undefined
    ? []
    : [element("span", [spriteIcon(icon, "lg")], { className: ["sw-card__icon"] })];
}

/** One card: a link when it has an `href`, with its illustration or icon on top. */
export function docCard({
  title,
  body,
  href,
  icon,
  illustration,
  screenshot,
  cta,
  badge,
}: DocCard): HastNode {
  const art = card_art(icon, illustration, screenshot);
  const heading = element("span", [text(title)], { className: ["sw-card__title"] });
  const content = [
    ...art,
    badge === undefined
      ? heading
      : element("span", [heading, badge], { className: ["sw-card__heading"] }),
    element("div", body, { className: ["sw-card__body"] }),
    ...(cta === undefined || href === undefined
      ? []
      : [element("span", [text(cta), spriteIcon("arrow-right")], { className: ["sw-card__cta"] })]),
  ];
  return href === undefined
    ? element("div", content, { className: ["sw-doc-card"] })
    : element("a", content, { className: ["sw-doc-card"], href });
}

/** Paragraph wrappers MDX adds around inline content of block components. */
function unwrap_paragraph(children: ContentNode[]): ContentNode[] {
  const elements = children.filter((child) => !(child.type === "text" && !child.value?.trim()));
  const only = elements[0];
  return elements.length === 1 && only?.tagName === "p" ? (only.children ?? []) : children;
}

function accordion(node: ContentNode): ContentNode {
  const title = required(node, "title");
  const description = attribute(node, "description");
  const open = attribute(node, "defaultOpen") === "true";
  const id = attribute(node, "id") ?? anchorOf(title);
  return element(
    "details",
    [
      element(
        "summary",
        [
          element("span", [text(title)], { className: ["sw-accordion__title"] }),
          ...(description === undefined
            ? []
            : [element("span", [text(description)], { className: ["sw-accordion__description"] })]),
          spriteIcon("chevron-down"),
        ],
        {},
      ),
      element("div", node.children ?? [], { className: ["sw-accordion__body"] }),
    ],
    { className: ["sw-accordion"], id, ...(open ? { open: true } : {}) },
  );
}

function accordion_group(node: ContentNode): ContentNode {
  return element("div", node.children ?? [], { className: ["sw-accordion-group"] });
}

function frame(node: ContentNode): ContentNode {
  const caption = attribute(node, "caption");
  const tablet_caption = attribute(node, "tabletCaption");
  const phone_caption = attribute(node, "phoneCaption");
  const hint = attribute(node, "hint");
  // With narrow crops inside, each width shows the caption of its own image.
  const caption_text =
    caption === undefined
      ? []
      : tablet_caption === undefined || phone_caption === undefined
        ? caption_nodes(caption)
        : [
          element("span", caption_nodes(caption), { className: ["sw-frame__caption--wide"] }),
          element("span", caption_nodes(tablet_caption), {
            className: ["sw-frame__caption--tablet"],
          }),
          element("span", caption_nodes(phone_caption), {
            className: ["sw-frame__caption--narrow"],
          }),
        ];
  return element(
    "figure",
    [
      ...(hint === undefined
        ? []
        : [element("p", [text(hint)], { className: ["sw-frame__hint"] })]),
      element("div", node.children ?? [], { className: ["sw-frame__media"] }),
      ...(caption_text.length === 0 ? [] : [element("figcaption", caption_text, {})]),
    ],
    { className: ["sw-frame"] },
  );
}

/** The width a screenshot shows at in the docs column, for the browser's pick of 1× or 2×. */
const PAGE_SHOT_SIZES = "(max-width: 48rem) 100vw, 46rem";
/** The width of a screenshot across the top of a card in a two-column card group. */
const CARD_SHOT_SIZES = "(max-width: 40rem) 100vw, 23rem";
/** The width a narrow crop shows at: the column, the page and frame gutters taken off. */
const NARROW_SHOT_SIZES = "calc(100vw - 4rem)";

/**
 * One theme's capture: the 1× and 2× AVIF files, lazy, so only the shown
 * theme's file loads, and only the resolution the layout needs.
 */
function themed_shot(
  name: string,
  theme: "light" | "dark",
  alt: string,
  size: ShotSize,
  sizes: string,
) {
  const { width, height } = SHOT_SIZES[size];
  return element("img", [], {
    className: ["sw-shot", `sw-shot--${theme}`],
    src: shotUrl(name, theme, 1),
    srcSet: `${shotUrl(name, theme, 1)} ${width}w, ${shotUrl(name, theme, 2)} ${width * 2}w`,
    sizes,
    alt,
    width,
    height,
    // Eager loading would fetch the hidden theme too; a lazy image in view loads at once.
    loading: "lazy",
    decoding: "async",
  });
}

/** Both themes' captures; CSS shows the one that matches the page. */
function themed_shots(
  name: string,
  alt: string,
  size: ShotSize,
  sizes: string,
  variant?: "wide" | "tablet" | "narrow",
): ContentNode {
  return element(
    "span",
    [themed_shot(name, "light", alt, size, sizes), themed_shot(name, "dark", alt, size, sizes)],
    { className: variant === undefined ? ["sw-shots"] : ["sw-shots", `sw-shots--${variant}`] },
  );
}

/** A screenshot placed in a Markdown page: its capture, alt text, caption and size. */
export interface FramedShot {
  readonly name: string;
  readonly alt: string;
  readonly caption: string;
  readonly size?: ShotSize;
  /** Crops of the same view for tablets and phones, each with its own alt text and caption. */
  readonly narrow?: {
    readonly tablet: FramedCrop;
    readonly phone: FramedCrop;
  };
}

/** A tablet or phone crop of a framed screenshot. */
export interface FramedCrop {
  readonly name: string;
  readonly alt: string;
  readonly caption: string;
}

/**
 * The markup of `<Frame caption><Screenshot name alt size /></Frame>`, for the
 * placement table (art/docs-pictures.ts), which puts screenshots into Markdown pages.
 * With `narrow` crops, each width shows its own crop and caption, as
 * `<Screenshot tablet phone>` in a `<Frame>` with three captions does.
 */
export function framedShot(shot: FramedShot): HastNode {
  const { narrow } = shot;
  const size = shot.size ?? "app";
  const media =
    narrow === undefined
      ? themed_shots(shot.name, shot.alt, size, PAGE_SHOT_SIZES)
      : element(
        "span",
        [
          themed_shots(shot.name, shot.alt, size, PAGE_SHOT_SIZES, "wide"),
          themed_shots(
            narrow.tablet.name,
            narrow.tablet.alt,
            "sectionTablet",
            NARROW_SHOT_SIZES,
            "tablet",
          ),
          themed_shots(
            narrow.phone.name,
            narrow.phone.alt,
            "sectionPhone",
            NARROW_SHOT_SIZES,
            "narrow",
          ),
        ],
        { className: ["sw-shots-set"] },
      );
  const caption =
    narrow === undefined
      ? caption_nodes(shot.caption)
      : [
        element("span", caption_nodes(shot.caption), { className: ["sw-frame__caption--wide"] }),
        element("span", caption_nodes(narrow.tablet.caption), {
          className: ["sw-frame__caption--tablet"],
        }),
        element("span", caption_nodes(narrow.phone.caption), {
          className: ["sw-frame__caption--narrow"],
        }),
      ];
  return element(
    "figure",
    [
      element("div", [media], { className: ["sw-frame__media"] }),
      element("figcaption", caption, {}),
    ],
    { className: ["sw-frame"] },
  );
}

/**
 * A screenshot from the committed capture script, in the light and the dark
 * theme. The hidden theme's image is `display: none` and lazy, so it never
 * loads; a theme switch loads the other one then.
 */
function screenshot(node: ContentNode): ContentNode {
  const name = required(node, "name");
  const alt = required(node, "alt");
  const size = (attribute(node, "size") ?? "app") as ShotSize;
  if (!(size in SHOT_SIZES))
    throw new Error(`<Screenshot size> is one of ${Object.keys(SHOT_SIZES)}`);
  const tablet = attribute(node, "tablet");
  const phone = attribute(node, "phone");
  if (tablet === undefined || phone === undefined) {
    return themed_shots(name, alt, size, PAGE_SHOT_SIZES);
  }
  // Tablets and phones show their own crops, each with its own alt text; CSS
  // shows one of the three, and the hidden ones never load.
  return element(
    "span",
    [
      themed_shots(name, alt, size, PAGE_SHOT_SIZES, "wide"),
      themed_shots(tablet, required(node, "tabletAlt"), "tablet", NARROW_SHOT_SIZES, "tablet"),
      themed_shots(phone, required(node, "phoneAlt"), "phone", NARROW_SHOT_SIZES, "narrow"),
    ],
    { className: ["sw-shots-set"] },
  );
}

/**
 * A diagram from `public/figures/diagrams/<name>.svg`, drawn with design-system
 * custom properties, so one cached file follows the page theme.
 */
function diagram(node: ContentNode): ContentNode {
  const name = required(node, "name");
  const alt = required(node, "alt");
  const caption = attribute(node, "caption");
  const width = required(node, "width");
  const height = required(node, "height");
  const title_id = `diagram-${name}`;
  const svg = element(
    "svg",
    [
      element("title", [text(alt)], { id: title_id }),
      element("use", [], { href: `${DIAGRAMS_PATH}${name}.svg#fig` }),
    ],
    {
      className: ["sw-diagram"],
      viewBox: `0 0 ${width} ${height}`,
      role: "img",
      ariaLabelledBy: title_id,
    },
  );
  return element(
    "figure",
    [
      element("div", [svg], { className: ["sw-frame__media"] }),
      ...(caption === undefined ? [] : [element("figcaption", caption_nodes(caption), {})]),
    ],
    { className: ["sw-frame", "sw-frame--diagram"] },
  );
}

/**
 * A screenshot with numbered markers. `points` lists `[x, y]` positions in
 * percent of the image; the component's children are the list the numbers
 * refer to, in the same order.
 */
function annotated(node: ContentNode): ContentNode {
  const points = JSON.parse(required(node, "points")) as Array<[number, number]>;
  const caption = attribute(node, "caption");
  const markers = points.map(([x, y], index) =>
    element("span", [text(String(index + 1))], {
      className: ["sw-annotated__marker"],
      style: `left:${x}%;top:${y}%`,
      ariaHidden: "true",
    }),
  );
  const list = (node.children ?? []).find((child) => child.tagName === "ol");
  if (list === undefined)
    throw new Error("<Annotated> needs a numbered list of what each marker shows");
  list.properties = { ...list.properties, className: ["sw-annotated__list"] };
  return element(
    "figure",
    [
      element("div", [screenshot(node), ...markers], {
        className: ["sw-frame__media", "sw-annotated__media"],
      }),
      list,
      ...(caption === undefined ? [] : [element("figcaption", caption_nodes(caption), {})]),
    ],
    { className: ["sw-frame", "sw-annotated"] },
  );
}

/**
 * Two panes, labelled. Two blocks are the two panes; with more, a `---` line
 * between them splits the before blocks from the after blocks, such as an
 * install command and the code under it. Code panes read as a diff: the
 * before above the after, each label the title bar of its code, as "0.7 ·
 * before" and "0.8.0 · after".
 */
function compare(node: ContentNode): ContentNode {
  const labels = [attribute(node, "before") ?? "Before", attribute(node, "after") ?? "After"];
  const blocks = (node.children ?? []).filter(
    (child) => child.type === "element" || child.type === "mdxJsxFlowElement",
  );
  const split = blocks.findIndex((child) => child.tagName === "hr");
  const groups =
    split === -1
      ? blocks.map((block) => [block])
      : [blocks.slice(0, split), blocks.slice(split + 1)];
  if (groups.length !== 2 || groups.some((group) => group.length === 0)) {
    throw new Error(
      "<Compare> holds two blocks, or blocks split by a --- line: before, then after",
    );
  }
  const is_code = groups.flat().every((block) => block.tagName === "pre");
  const sides = ["before", "after"] as const;
  const panes = groups.map((group) =>
    group.length === 1
      ? (group[0] as ContentNode)
      : element("div", group, { className: ["sw-compare__stack"] }),
  );
  return element(
    "div",
    panes.map((pane, index) =>
      element(
        "div",
        [
          element(
            "p",
            [
              text(labels[index] ?? ""),
              ...(is_code
                ? [
                  element("span", [text(` · ${sides[index]}`)], {
                    className: ["sw-compare__side"],
                  }),
                ]
                : []),
            ],
            { className: ["sw-compare__label"] },
          ),
          pane,
        ],
        { className: ["sw-compare__pane"], dataSide: sides[index] },
      ),
    ),
    { className: ["sw-compare"], ...(is_code ? { dataKind: "code" } : {}) },
  );
}

/** The class `renderSectionCards` (section-cards.ts) fills with the related pages' rows. */
export const RELATED_CLASS = "sw-related";

/**
 * `<Related pages={[…]} />`: links to the pages to read next. Each row's
 * title and text are the page's own sidebar label and description, filled in
 * by `renderSectionCards`, so a renamed page needs no edit here.
 */
function related(node: ContentNode): ContentNode {
  const pages = list_attribute(node, "pages");
  if (pages.length === 0) throw new Error("<Related> needs a pages list");
  return element("div", [], { className: [RELATED_CLASS], dataPages: pages.join(" ") });
}

/**
 * A highlight's picture: a capture from the screenshot script, or `null`
 * for a highlight that has no view to show, such as speed or an API.
 */
interface HighlightPicture {
  readonly shot: string;
  readonly alt: string;
  readonly size?: ShotSize;
}

/** The width of a highlight's picture: the full column for the first, half for the rest. */
const LEAD_HIGHLIGHT_SIZES = "(max-width: 48rem) 100vw, 46rem";
const HIGHLIGHT_SIZES = "(max-width: 40rem) 100vw, 23rem";

/**
 * `<Highlights pictures={[…]}>` around a release's list of highlights: each
 * item, a bold title and one paragraph, becomes a card with the picture at
 * the same position in `pictures`. The text stays the list's own, so the
 * release notes are written once; the first card spans the row.
 */
function highlights(node: ContentNode): ContentNode {
  const list = (node.children ?? []).find((child) => child.tagName === "ul");
  if (list === undefined) throw new Error("<Highlights> wraps a bulleted list");
  const items = (list.children ?? []).filter((child) => child.tagName === "li");
  const pictures = JSON.parse(required(node, "pictures")) as (HighlightPicture | null)[];
  if (pictures.length !== items.length) {
    throw new Error(`<Highlights> has ${items.length} items and ${pictures.length} pictures`);
  }
  const cards = items.map((item, index) => {
    const content = unwrap_paragraph(item.children ?? []);
    const [first, ...rest] = content;
    if (first?.tagName !== "strong") {
      throw new Error("Each highlight starts with its title in bold");
    }
    const picture = pictures[index] ?? null;
    const shots =
      picture === null
        ? []
        : [
          {
            ...themed_shots(
              picture.shot,
              picture.alt,
              picture.size ?? "highlight",
              index === 0 ? LEAD_HIGHLIGHT_SIZES : HIGHLIGHT_SIZES,
            ),
            properties: { className: ["sw-shots", "sw-highlight__shot"] },
          },
        ];
    return element(
      "li",
      [
        ...shots,
        // The list's bold title ends in a period; the card's heading does not.
        element(
          "h3",
          (first.children ?? []).map((child) =>
            child.type === "text" ? text((child.value ?? "").replace(/\.\s*$/, "")) : child,
          ),
          {
            className: ["sw-highlight__title"],
          },
        ),
        element("p", rest, { className: ["sw-highlight__body"] }),
      ],
      { className: picture === null ? ["sw-highlight", "sw-highlight--text"] : ["sw-highlight"] },
    );
  });
  return element("ul", cards, { className: ["sw-highlights"] });
}

/** One breaking change as the upgrade checklist lists it. */
interface ChangeEntry {
  readonly id: string;
  readonly title: string;
  readonly who: string;
  /** The `AUDIENCES` it reaches, or none for a change that reaches everyone. */
  readonly audiences: readonly Audience[];
}

/**
 * What a reader may do with Sheetwrite, as the upgrade checklist's filter
 * offers it: a `<Change for>` names the ones it reaches, or `everyone`.
 * styles/content/release.css shows a row for each one ticked.
 */
const AUDIENCES = {
  setup: "I install or set up the engine",
  api: "I call the grid or document API",
  addons: "I write add-ons or host functions",
  sync: "I store snapshots or sync documents",
  views: "I show charts, pivots or dashboards",
  styles: "I restyle the grid with CSS",
} as const;

type Audience = keyof typeof AUDIENCES;

function audiences_of(node: ContentNode, title: string): readonly Audience[] {
  const names = required(node, "for").split(/\s+/);
  if (names.length === 1 && names[0] === "everyone") return [];
  for (const name of names) {
    if (!Object.hasOwn(AUDIENCES, name)) {
      throw new Error(
        `<Change title="${title}"> for "${name}" is everyone or one of ${Object.keys(AUDIENCES).join(", ")}`,
      );
    }
  }
  return names as Audience[];
}

/** Inline code marks out of a title or line, for a plain-text list. */
function plain(value: string): string {
  return value.replaceAll("`", "");
}

/**
 * `<Change title who search>`: one breaking change of an upgrade guide as a
 * card. The body says what changed; `<Why>` says why; a `<Compare>` shows
 * the code before and after; `search` lists what to look for in your code to
 * tell whether the change reaches it, and `who` says whom it reaches.
 */
function change(node: ContentNode, entries: ChangeEntry[]): ContentNode {
  const title = required(node, "title");
  const who = required(node, "who");
  // The id rehype-slug gives the same heading, so links to it keep working.
  const id =
    attribute(node, "id") ??
    title
      .toLowerCase()
      .replace(/[^\p{Letter}\p{Mark}\p{Number}\p{Connector_Punctuation} -]/gu, "")
      .replaceAll(" ", "-");
  const search = list_attribute(node, "search");
  entries.push({ id, title, who, audiences: audiences_of(node, title) });
  const body = node.children ?? [];
  const why = body.filter((child) => child.name === "Why");
  // Compare renders before its Change (the tree is visited children first).
  const compares = body.filter((child) => {
    const classes = child.properties?.className;
    return Array.isArray(classes) && classes.includes("sw-compare");
  });
  const what = body.filter((child) => !why.includes(child) && !compares.includes(child));
  const section = (label: string, children: ContentNode[], modifier: string) =>
    element(
      "div",
      [
        element("p", [text(label)], { className: ["sw-change__label"] }),
        element("div", children, { className: ["sw-change__content"] }),
      ],
      { className: ["sw-change__part", `sw-change__part--${modifier}`] },
    );
  return element(
    "section",
    [
      element(
        "header",
        [
          element("h2", caption_nodes(title), { className: ["sw-change__title"], id }),
          element("p", caption_nodes(who), { className: ["sw-change__who"] }),
        ],
        { className: ["sw-change__head"] },
      ),
      section("What changed", what, "what"),
      ...(why.length === 0
        ? []
        : [
          section(
            "Why",
            why.flatMap((child) => child.children ?? []),
            "why",
          ),
        ]),
      ...compares,
      ...(search.length === 0
        ? []
        : [
          section(
            "Are you affected?",
            [
              element(
                "p",
                [
                  text(
                    search.length === 1
                      ? "Yes, if your code has "
                      : "Yes, if your code has any of ",
                  ),
                  ...search.flatMap((term, index) => [
                    ...(index === 0 ? [] : [text(index === search.length - 1 ? " or " : ", ")]),
                    element("code", [text(term)], {}),
                  ]),
                  text("."),
                ],
                {},
              ),
            ],
            "affected",
          ),
        ]),
    ],
    { className: ["sw-change"], ariaLabelledBy: id },
  );
}

/**
 * `<Checklist />`: the page's breaking changes, one checkbox each, each
 * title a link to its card: first the ones for everyone, then the rest in
 * page order, under a filter of what the reader does (`AUDIENCES`). The
 * filter works by CSS; lib/upgrade-filter.ts counts the rows it shows and
 * remembers the choice. The ticks are the reader's own notes: nothing is
 * sent anywhere.
 */
function checklist(entries: readonly ChangeEntry[]): ContentNode {
  if (entries.length === 0) throw new Error("<Checklist /> needs <Change> cards on its page");
  const row = (entry: ChangeEntry) =>
    element(
      "li",
      [
        // A touch target around the box; the box is named by the title.
        element(
          "label",
          [
            element("input", [], {
              type: "checkbox",
              className: ["sw-checklist__box"],
              ariaLabelledBy: `check-${entry.id}`,
            }),
          ],
          { className: ["sw-checklist__tick"] },
        ),
        element(
          "div",
          [
            element("a", [text(plain(entry.title))], {
              className: ["sw-checklist__title"],
              href: `#${entry.id}`,
              id: `check-${entry.id}`,
            }),
            element("p", [text(plain(entry.who))], { className: ["sw-checklist__who"] }),
          ],
          { className: ["sw-checklist__text"] },
        ),
      ],
      {
        className: ["sw-checklist__row"],
        ...(entry.audiences.length === 0 ? {} : { dataFor: entry.audiences.join(" ") }),
      },
    );
  const group = (label: string, rows: readonly ChangeEntry[], modifier: string) =>
    element(
      "div",
      [
        element("p", [text(label)], { className: ["sw-checklist__group-label"] }),
        element("ol", rows.map(row), { className: ["sw-checklist"] }),
      ],
      { className: ["sw-checklist__group", `sw-checklist__group--${modifier}`] },
    );
  const everyone = entries.filter((entry) => entry.audiences.length === 0);
  const some = entries.filter((entry) => entry.audiences.length > 0);
  const used = Object.entries(AUDIENCES).filter(([name]) =>
    some.some((entry) => entry.audiences.includes(name as Audience)),
  );
  return element(
    "div",
    [
      element(
        "fieldset",
        [
          element("legend", [text("Which of these apply to you?")], {
            className: ["sw-audience__legend"],
          }),
          element(
            "div",
            used.map(([name, label]) =>
              element(
                "label",
                [
                  element("input", [], {
                    type: "checkbox",
                    name: "audience",
                    value: name,
                    className: ["sw-audience__box"],
                  }),
                  element("span", [text(label)], {}),
                ],
                { className: ["sw-audience__option"] },
              ),
            ),
            { className: ["sw-audience__options"] },
          ),
          element("p", [text(`All ${entries.length} changes`)], {
            className: ["sw-audience__count"],
            ariaLive: "polite",
            dataTotal: String(entries.length),
          }),
        ],
        { className: ["sw-audience"] },
      ),
      group("For everyone", everyone, "everyone"),
      group("If it applies", some, "some"),
    ],
    { className: ["sw-upgrade-list"] },
  );
}

function badge(node: ContentNode): ContentNode {
  const color = attribute(node, "color") ?? "gray";
  const tone = BADGE_TONES[color];
  if (tone === undefined) {
    throw new Error(`<Badge color> is one of ${Object.keys(BADGE_TONES).join(", ")}`);
  }
  return element("span", unwrap_paragraph(node.children ?? []), {
    className: ["sw-badge"],
    dataTone: tone,
    dataSize: attribute(node, "size") ?? "md",
  });
}

let tooltip_count = 0;

/** A term with a definition shown on hover and focus, by CSS. */
function tooltip(node: ContentNode): ContentNode {
  const tip = required(node, "tip");
  const headline = attribute(node, "headline");
  const href = attribute(node, "href");
  const id = `tooltip-${(tooltip_count += 1)}`;
  const term = unwrap_paragraph(node.children ?? []);
  const bubble = element(
    "span",
    [
      ...(headline === undefined ? [] : [element("strong", [text(headline)], {})]),
      element("span", [text(tip)], {}),
    ],
    { className: ["sw-tooltip__tip"], role: "tooltip", id },
  );
  const trigger =
    href === undefined
      ? element("span", term, { className: ["sw-tooltip__term"], tabIndex: 0, ariaDescribedBy: id })
      : element("a", term, { className: ["sw-tooltip__term"], href, ariaDescribedBy: id });
  return element("span", [trigger, bubble], { className: ["sw-tooltip"] });
}

/**
 * A changelog entry for one release: its date (or "Next"), version and
 * summary come from `lib/releases.ts`, so the page, the release list and the
 * RSS feed read one registry. The body holds the entry's figures and notes.
 */
function update(node: ContentNode): ContentNode {
  const version = required(node, "version");
  const release = RELEASES.find((entry) => entry.version === version);
  if (release === undefined)
    throw new Error(`<Update version="${version}"> is not in lib/releases.ts`);
  const tags = list_attribute(node, "tags");
  // An id such as v0-7-0: a version's dots do not survive a slug.
  const id = `v${version.replaceAll(".", "-")}`;
  const when =
    release.unreleased === true
      ? element("span", [text("Next release")], { className: ["sw-update__date"] })
      : element("time", [text(releaseDate(release))], {
        className: ["sw-update__date"],
        dateTime: release.date,
      });
  const meta = element(
    "div",
    [
      // The version is the entry's heading, so "On this page" lists versions.
      element(
        "h2",
        [
          element("a", [text(release.unreleased === true ? `${version} (next)` : version)], {
            href: releaseHref(version),
          }),
        ],
        { className: ["sw-update__version"], id },
      ),
      when,
      ...(tags.length === 0
        ? []
        : [
          element(
            "span",
            tags.map((tag) =>
              element("span", [text(tag)], {
                className: ["sw-badge"],
                dataTone: "neutral",
                dataSize: "sm",
              }),
            ),
            { className: ["sw-update__tags"] },
          ),
        ]),
    ],
    { className: ["sw-update__meta"] },
  );
  return element(
    "section",
    [
      meta,
      element(
        "div",
        [
          element("p", [text(release.summary)], { className: ["sw-update__title"] }),
          ...(node.children ?? []),
        ],
        { className: ["sw-update__body"] },
      ),
    ],
    { className: ["sw-update"], ariaLabelledBy: id },
  );
}

const STATIC: Partial<Record<ComponentName, (node: ContentNode) => ContentNode>> = {
  Steps: steps,
  CardGroup: card_group,
  Card: card,
  AccordionGroup: accordion_group,
  Accordion: accordion,
  Frame: frame,
  Screenshot: screenshot,
  Diagram: diagram,
  Annotated: annotated,
  Compare: compare,
  Badge: badge,
  Tooltip: tooltip,
  Update: update,
  Related: related,
  Highlights: highlights,
};

const jsx_attribute = (name: string, value: string): JsxAttribute => ({
  type: "mdxJsxAttribute",
  name,
  value,
});

/** The `title="…"` of a fence's meta, and the meta without it. */
function fence_title(pre: ContentNode): string {
  const code = pre.children?.find((child) => child.tagName === "code");
  const meta = typeof code?.data?.meta === "string" ? code.data.meta : "";
  const match = /\btitle="([^"]*)"/.exec(meta);
  if (code === undefined || match?.[1] === undefined) {
    throw new Error('Each fence in <CodeGroup> needs a title="…", which names its tab');
  }
  code.data = { ...code.data, meta: meta.replace(match[0], "").trim() };
  return match[1];
}

/**
 * A CodeGroup becomes Tabs with one Tab per fence, titled by the fence's
 * title, drawn as the code block's title bar. The fences stay children, so
 * Expressive Code and the "Try it" step see ordinary code blocks.
 */
function code_group(node: ContentNode): ContentNode {
  const fences = (node.children ?? []).filter((child) => child.tagName === "pre");
  const sync = attribute(node, "sync");
  return {
    type: "mdxJsxFlowElement",
    name: "Tabs",
    attributes: [
      jsx_attribute("variant", "code"),
      jsx_attribute("label", "Code examples"),
      ...(sync === undefined ? [] : [jsx_attribute("sync", sync)]),
    ],
    children: fences.map((pre) => ({
      type: "mdxJsxFlowElement",
      name: "Tab",
      attributes: [jsx_attribute("title", fence_title(pre))],
      children: [pre],
    })),
  };
}

/**
 * Components that render in the browser, each with the module that exports
 * them (from the docs root). A page imports one only when it uses it.
 */
const RUNTIME_MODULES = {
  Tabs: { module: "/src/components/Tabs.tsx", names: ["Tab", "Tabs"] },
  LiveGrid: { module: "/src/components/LiveGrid.tsx", names: ["LiveGrid"] },
} as const;

type RuntimeComponent = keyof typeof RUNTIME_MODULES;

/** `import { …names } from "<module>"`, as an MDX ESM node. */
function runtime_import({
  module,
  names,
}: (typeof RUNTIME_MODULES)[RuntimeComponent]): ContentNode {
  const specifiers = names.map((name) => ({
    type: "ImportSpecifier",
    imported: { type: "Identifier", name },
    local: { type: "Identifier", name },
  }));
  return {
    type: "mdxjsEsm",
    value: "",
    data: {
      estree: {
        type: "Program",
        sourceType: "module",
        body: [
          {
            type: "ImportDeclaration",
            specifiers,
            source: { type: "Literal", value: module, raw: JSON.stringify(module) },
          },
        ],
      },
    },
  };
}

/** The figure kit's stylesheet: frames, screenshots, diagrams and comparisons. */
export const FIGURES_STYLESHEET = "/src/styles/content/figures.css";

/** Release notes' highlights and an upgrade guide's checklist and change cards. */
const RELEASE_STYLESHEET = "/src/styles/content/release.css";

/**
 * Components whose styles most pages never need, each with its stylesheet
 * (from the docs root). A page that uses one exports the stylesheet's URL in
 * `stylesheets`, and the docs route links it in the page head.
 */
const PAGE_STYLESHEETS: Partial<Record<ComponentName, string>> = {
  Accordion: "/src/styles/content/accordion.css",
  AccordionGroup: "/src/styles/content/accordion.css",
  Frame: FIGURES_STYLESHEET,
  Screenshot: FIGURES_STYLESHEET,
  Diagram: FIGURES_STYLESHEET,
  Annotated: FIGURES_STYLESHEET,
  Compare: FIGURES_STYLESHEET,
  Update: "/src/styles/content/update.css",
  Highlights: RELEASE_STYLESHEET,
  Change: RELEASE_STYLESHEET,
  Checklist: RELEASE_STYLESHEET,
};

/**
 * `import s0 from "<sheet>?url"; … export const stylesheets = [s0, …]`, as one
 * MDX ESM node: the URLs of the page's stylesheets after the build.
 */
function stylesheets_export(sheets: readonly string[]): ContentNode {
  const local = (index: number) => ({ type: "Identifier", name: `stylesheet${index}` });
  return {
    type: "mdxjsEsm",
    value: "",
    data: {
      estree: {
        type: "Program",
        sourceType: "module",
        body: [
          ...sheets.map((sheet, index) => ({
            type: "ImportDeclaration",
            specifiers: [{ type: "ImportDefaultSpecifier", local: local(index) }],
            source: { type: "Literal", value: `${sheet}?url`, raw: JSON.stringify(`${sheet}?url`) },
          })),
          {
            type: "ExportNamedDeclaration",
            specifiers: [],
            source: null,
            declaration: {
              type: "VariableDeclaration",
              kind: "const",
              declarations: [
                {
                  type: "VariableDeclarator",
                  id: { type: "Identifier", name: "stylesheets" },
                  init: {
                    type: "ArrayExpression",
                    elements: sheets.map((_, index) => local(index)),
                  },
                },
              ],
            },
          },
        ],
      },
    },
  };
}

/** A release post's version, from its source path: `…/releases/0.6.1.md`. */
const RELEASE_POST = /\/content\/docs\/releases\/(\d+\.\d+\.\d+)\.mdx?$/;

/**
 * The strip that opens a release post: its date (or that it is the next
 * release), steps to the older and newer posts, and, once published, the
 * install command for that version. Static, so only release posts carry it.
 */
function release_strip(href: string): ContentNode[] {
  const context = releaseContext(href);
  if (context === undefined) throw new Error(`${href} is not in lib/releases.ts`);
  const { release, newer, older } = context;
  const link = (to: string, children: ContentNode[], rel?: string) =>
    element("a", children, { href: to, ...(rel === undefined ? {} : { rel }) });
  const strip = element(
    "nav",
    [
      release.unreleased === true
        ? element("span", [text("Next release, not published yet")])
        : element("span", [
          text("Released "),
          element("time", [text(releaseDate(release))], { dateTime: release.date }),
        ]),
      ...(release === LATEST_RELEASE
        ? [element("span", [text("Latest")], { className: ["sw-release-strip__latest"] })]
        : []),
      ...(older === undefined
        ? []
        : [
          link(
            releaseHref(older.version),
            [spriteIcon("arrow-left"), text(` ${older.version}`)],
            "prev",
          ),
        ]),
      ...(newer === undefined
        ? []
        : [
          link(
            releaseHref(newer.version),
            [text(`${newer.version} `), spriteIcon("arrow-right")],
            "next",
          ),
        ]),
      link(RELEASES_HREF, [text("All releases")]),
    ],
    { ariaLabel: "Release versions", className: ["sw-release-strip"], dataPagefindIgnore: "" },
  );
  if (release.unreleased === true) return [strip];
  return [
    strip,
    {
      type: "mdxJsxFlowElement",
      name: "PackageCommand",
      attributes: [
        jsx_attribute(
          "note",
          `Update each adapter and add-on you use to ${release.version} too: all packages release together.`,
        ),
        jsx_attribute("packages", `@sheetwrite/core@${release.version}`),
      ],
      children: [],
    },
  ];
}

/** `data-caption` → `dataCaption`, the property name hast gives an attribute. */
function property_name(attribute_name: string): string {
  if (attribute_name === "class") return "className";
  if (attribute_name === "for") return "htmlFor";
  return attribute_name.replace(/-([a-z])/g, (_match, letter: string) => letter.toUpperCase());
}

/**
 * An HTML element an MDX page writes, such as `<div class="sw-grid-result">`,
 * as the hast element a Markdown page's raw HTML becomes, so the plugins that
 * read class names (grid results, section cards) see both alike. An element
 * with an `{expression}` attribute stays JSX.
 */
function static_html(node: ContentNode): ContentNode | undefined {
  if (node.type !== "mdxJsxFlowElement" && node.type !== "mdxJsxTextElement") return undefined;
  if (typeof node.name !== "string" || !/^[a-z][a-z0-9]*$/.test(node.name)) return undefined;
  const properties: Record<string, string | string[] | boolean> = {};
  for (const item of node.attributes ?? []) {
    if (item.type !== "mdxJsxAttribute") return undefined;
    if (item.value === null || item.value === undefined) {
      properties[property_name(item.name)] = true;
    } else if (typeof item.value === "string") {
      properties[property_name(item.name)] =
        item.name === "class" ? item.value.split(/\s+/).filter(Boolean) : item.value;
    } else {
      return undefined;
    }
  }
  return element(node.name, node.children ?? [], properties);
}

function is_component(node: ContentNode): node is ContentNode & { name: ComponentName } {
  return (
    (node.type === "mdxJsxFlowElement" || node.type === "mdxJsxTextElement") &&
    typeof node.name === "string" &&
    node.name in CONTENT_COMPONENTS
  );
}

/**
 * The rehype plugin: runs before Expressive Code, so fences inside a tab or a
 * step are highlighted as usual, and before rehype-slug, so step titles get
 * anchors and appear in "On this page".
 */
export function contentComponents() {
  return (tree: ContentNode, file: { path?: string }): void => {
    const used = new Set<RuntimeComponent>();
    const sheets = new Set<string>();
    const changes: ChangeEntry[] = [];
    let checklist_node: ContentNode | undefined;
    const visit = (node: ContentNode): ContentNode => {
      if (node.children !== undefined) node.children = node.children.map(visit);
      if (!is_component(node)) return static_html(node) ?? node;
      const sheet = PAGE_STYLESHEETS[node.name];
      if (sheet !== undefined) sheets.add(sheet);
      // A card's screenshot swaps with the theme, as figure screenshots do.
      if (node.name === "Card" && attribute(node, "screenshot") !== undefined) {
        sheets.add(FIGURES_STYLESHEET);
      }
      if (node.name === "Tabs" || node.name === "Tab") {
        used.add("Tabs");
        return node;
      }
      if (node.name === "CodeGroup") {
        used.add("Tabs");
        return code_group(node);
      }
      if (node.name === "LiveGrid") {
        used.add("LiveGrid");
        return node;
      }
      const tone = node.name in CALLOUTS ? CALLOUTS[node.name as keyof typeof CALLOUTS] : undefined;
      if (tone !== undefined) {
        return callout(tone, node.children ?? [], {
          title: attribute(node, "title"),
          glyph: callout_glyph(node),
        });
      }
      if (node.name === "Change") return change(node, changes);
      if (node.name === "Checklist") {
        // Filled once every Change on the page is known.
        checklist_node = element("div", [], {});
        return checklist_node;
      }
      const render = STATIC[node.name];
      // Step renders inside Steps, and Why inside Change.
      return render === undefined ? node : render(node);
    };
    visit(tree);
    if (checklist_node !== undefined) Object.assign(checklist_node, checklist(changes));
    const imports = [...used].map((name) => runtime_import(RUNTIME_MODULES[name]));
    const styles = sheets.size === 0 ? [] : [stylesheets_export([...sheets])];
    const version = RELEASE_POST.exec(file.path ?? "")?.[1];
    const strip = version === undefined ? [] : release_strip(releaseHref(version));
    tree.children = [...imports, ...styles, ...strip, ...(tree.children ?? [])];
  };
}
