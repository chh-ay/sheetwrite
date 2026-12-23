// Shared parts of the UI sweep (README.md here): browser contexts for each
// combination, the in-page layout checks and the capture record.
import { mkdirSync, appendFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { alignment_checks } from "./alignment.mjs";

/** The checkout whose built docs the sweep reads; its `node_modules` supply Playwright. */
export const CHECKOUT =
  process.env.SWEEP_CHECKOUT ?? fileURLToPath(new URL("../../", import.meta.url));
/**
 * The docs server the pages open. run.mjs sets `SWEEP_SITE` to the server it
 * started; a script run alone, such as probe.mjs, reads `SWEEP_SITE` or port
 * `SWEEP_PORT` (4790 unset).
 */
const SWEEP_PORT = Number(process.env.SWEEP_PORT ?? 4790);
export const SITE = process.env.SWEEP_SITE ?? `http://127.0.0.1:${SWEEP_PORT}`;
export const OUT = process.env.SWEEP_OUT ?? join(CHECKOUT, "test-results/ui-sweep");

const require_from_checkout = createRequire(join(CHECKOUT, "package.json"));
const playwright = require_from_checkout("@playwright/test");

/** A finger's target on a coarse pointer, as `--sheetwrite-target-coarse` defaults it. */
const TOUCH_TARGET_PX = 44;
/** Contrast below this is unreadable for any text size (WCAG large-text AA). */
const MIN_CONTRAST = 3;
/** Contrast below this fails WCAG AA for body text. */
const BODY_CONTRAST = 4.5;
/** Centres or edges this close are aligned: sub-pixel layout rounds both ways. */
const ALIGN_SLACK_PX = 1;
/** A wider left offset in a column is a deliberate indent, not a stray one. */
const MAX_STRAY_INDENT_PX = 16;
/** A painted item up to this tall is a badge, icon or control a row centres; a taller one is a card. */
const MAX_INLINE_ITEM_PX = 64;
/** A `hover-not-gated` finding names its rule by this much of its selector. */
const MAX_SELECTOR_CHARS = 160;

/** The narrowest phone: the `checks` phase checks it, and no phase captures it. */
export const NARROW_PHONE = "320";
/** A small phone's width, for a run that asks for it (`--widths 375`): no default run takes it. */
const SMALL_PHONE = "375";
export const WIDTHS = {
  [NARROW_PHONE]: { viewport: { width: 320, height: 693 }, hasTouch: true, isMobile: true },
  [SMALL_PHONE]: { viewport: { width: 375, height: 667 }, hasTouch: true, isMobile: true },
  390: { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true },
  768: { viewport: { width: 768, height: 1024 } },
  1440: { viewport: { width: 1440, height: 900 } },
};
/** The widths the `pages` and `states` phases capture. */
export const CAPTURE_WIDTHS = Object.keys(WIDTHS).filter(
  (width) => width !== NARROW_PHONE && width !== SMALL_PHONE,
);
/** Whether `width` is a phone's, with a touch screen's coarse pointer. */
export const is_touch = (width) => WIDTHS[width].hasTouch === true;
export const THEMES = ["light", "dark"];
export const ENGINES = ["chromium", "webkit"];

export async function launch(engine) {
  return playwright[engine].launch();
}

/** A context for one width and theme, with the site's saved theme set before any script runs. */
export async function open_context(browser, width, theme) {
  const options = WIDTHS[width];
  const context = await browser.newContext({
    ...options,
    colorScheme: theme,
    // Captures and checks see surfaces where they rest, never mid-motion.
    reducedMotion: "reduce",
    baseURL: SITE,
    deviceScaleFactor: Number(process.env.SWEEP_DPR ?? 1),
  });
  await context.addInitScript((saved_theme) => {
    if (location.protocol.startsWith("http")) localStorage.setItem("sheetwrite-theme", saved_theme);
  }, theme);
  return context;
}

/** Collects console errors, page errors and failed requests until `take()` empties the list. */
export function watch_errors(page) {
  let errors = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(`console: ${message.text().slice(0, 300)}`);
  });
  page.on("pageerror", (error) => errors.push(`page: ${error.message.slice(0, 300)}`));
  page.on("response", (response) => {
    if (response.status() >= 400) errors.push(`http ${response.status()}: ${response.url()}`);
  });
  page.on("requestfailed", (request) => {
    const reason = request.failure()?.errorText ?? "failed";
    // A navigation away aborts the requests still in flight; that is not a page fault.
    if (!/ERR_ABORTED|cancelled|Load request cancelled/i.test(reason))
      errors.push(`request ${reason}: ${request.url()}`);
  });
  return {
    take() {
      const taken = errors;
      errors = [];
      return taken;
    },
  };
}

/**
 * The in-page layout checks. Runs inside the page, so it must stay
 * self-contained. `scope` limits the element checks to an overlay's subtree.
 */
function layout_checks({ touch, theme, scope, min_contrast, body_contrast, touch_target }) {
  const findings = [];
  const root = scope ? document.querySelector(scope) : document.body;
  if (!root) return [{ check: "scope-missing", element: scope, detail: "" }];
  const html = document.documentElement;

  if (!scope && html.scrollWidth > html.clientWidth + 1)
    findings.push({
      check: "page-horizontal-overflow",
      element: "html",
      detail: `${html.scrollWidth} > ${html.clientWidth}`,
    });

  const describe = (element) => {
    const classes = [...element.classList].slice(0, 2).join(".");
    const label =
      element.getAttribute("aria-label") ??
      element.getAttribute("title") ??
      element.textContent?.trim().replace(/\s+/g, " ").slice(0, 40) ??
      "";
    const role = element.getAttribute("role");
    return `${element.tagName.toLowerCase()}${classes ? "." + classes : ""}${role ? `[role=${role}]` : ""} "${label}"`;
  };

  /**
   * The sticky bar `element` is in (itself or an ancestor), or null: any of
   * the site's own, and a band of the spreadsheet as wide as its scroller (a
   * panel's pinned OK and Cancel, a table's header), which is where what
   * scrolls under it leaves view. A narrower sticky part of the spreadsheet
   * (a tab strip's buttons) over its scrolled content is checked as any
   * control is, apart from what tab_strip_lays allows.
   */
  const sticky_of = (element) => {
    const product = element.closest(".sheetwrite, .sheetwrite-scope") !== null;
    for (let node = element; node && node !== html; node = node.parentElement) {
      if (getComputedStyle(node).position !== "sticky") continue;
      if (!product) return node;
      let scroller = node.parentElement;
      while (scroller && scroller !== html && getComputedStyle(scroller).overflowY === "visible")
        scroller = scroller.parentElement;
      if (scroller && node.getBoundingClientRect().width >= scroller.clientWidth - EDGE_GAP_PX)
        return node;
    }
    return null;
  };

  /**
   * Whether the sheet tab strip lays `over` on `under` by design. Its scroll
   * arrows and + sit over the inactive tabs scrolled under them while it
   * marks that end cut (sheet-tabs.ts), which fades the cut tab or covers
   * it with the bar's surface; the active tab's ⋯ button sits in that tab's
   * own end padding.
   */
  const tab_strip_lays = (over, under) => {
    const tab = under.closest(".sheetwrite-tab");
    if (!tab) return false;
    if (tab.matches(".sheetwrite-tab-active"))
      return (
        over.closest(".sheetwrite-tab-options-button") !== null &&
        over.closest(".sheetwrite-tabstrip") === tab.closest(".sheetwrite-tabstrip")
      );
    const end = over.closest(".sheetwrite-tab-end, .sheetwrite-tab-scroll-previous");
    const host = end?.parentElement;
    if (!end || !host?.contains(tab)) return false;
    return end.matches(".sheetwrite-tab-end")
      ? host.hasAttribute("data-tabs-cut-end")
      : host.matches("[data-tabs-cut-start], [data-tabs-cover-start]");
  };
  const tab_strip_pair = (first, second) =>
    tab_strip_lays(first, second) || tab_strip_lays(second, first);

  const is_hidden_by_tree = (element) =>
    element.closest("[hidden], [aria-hidden='true'], [inert], template, noscript") !== null;

  /**
   * Whether `style` makes its box the containing block of fixed-position
   * descendants (CSS Transforms, Filter Effects, Containment): only then does
   * its overflow, or an ancestor's, clip them.
   */
  const holds_fixed = (style) =>
    style.transform !== "none" ||
    style.translate !== "none" ||
    style.rotate !== "none" ||
    style.scale !== "none" ||
    style.perspective !== "none" ||
    style.filter !== "none" ||
    (style.backdropFilter ?? "none") !== "none" ||
    /layout|paint|strict|content/.test(style.contain) ||
    /size/.test(style.containerType ?? "") ||
    style.contentVisibility === "auto" ||
    /transform|translate|rotate|scale|perspective|filter|contain/.test(style.willChange);

  /**
   * Whether an ancestor that clips its overflow hides `box` entirely, whether
   * one scrolls sideways, and the left and right of what the clipping
   * ancestors leave of `box` (a chart's control half out of the grid shows
   * only its part inside).
   */
  const ancestry = (element, box, { page_clips = true } = {}) => {
    let in_scroller = false;
    let in_scroller_y = false;
    let shown_left = box.left;
    let shown_right = box.right;
    let shown_top = box.top;
    let shown_bottom = box.bottom;
    // A fixed box escapes every ancestor's clip up to the one that holds it.
    let escaped = getComputedStyle(element).position === "fixed";
    for (let node = element.parentElement; node && node !== html; node = node.parentElement) {
      const style = getComputedStyle(node);
      const free = escaped && !holds_fixed(style);
      if (!free) escaped = false;
      if (style.position === "fixed") escaped = true;
      if (free) continue;
      // A modal dialog or an open popover is in the top layer, which its
      // ancestors' overflow does not clip; its own overflow still does.
      const top_layer = node.matches(":modal, :popover-open");
      // The page's own clip (`body { overflow-x: clip }`) hides what crosses
      // the window's edge rather than keeping it inside a part of the page.
      if (!page_clips && node === document.body) continue;
      if (style.overflowX === "visible" && style.overflowY === "visible") {
        if (top_layer) break;
        continue;
      }
      if (/auto|scroll/.test(style.overflowX)) in_scroller = true;
      if (/auto|scroll/.test(style.overflowY)) in_scroller_y = true;
      const clip = node.getBoundingClientRect();
      const width = Math.min(clip.right, box.right) - Math.max(clip.left, box.left);
      const height = Math.min(clip.bottom, box.bottom) - Math.max(clip.top, box.top);
      // A sliver under 2 px at a clipping ancestor's edge counts as clipped: Chromium
      // hit-tests it against what lies past the edge (a dialog's button row
      // 0.6 px below a 1.25 px sliver of a field).
      if (width < 2 || height < 2) return { clipped: true, in_scroller, in_scroller_y };
      if (style.overflowX !== "visible") {
        shown_left = Math.max(shown_left, clip.left);
        shown_right = Math.min(shown_right, clip.right);
      }
      if (style.overflowY !== "visible") {
        shown_top = Math.max(shown_top, clip.top);
        shown_bottom = Math.min(shown_bottom, clip.bottom);
      }
      if (top_layer) break;
    }
    return {
      clipped: false,
      in_scroller,
      in_scroller_y,
      shown_left,
      shown_right,
      shown_top,
      shown_bottom,
    };
  };

  const is_shown = (element, box) => {
    if (box.width <= 1 || box.height <= 1) return false;
    // A closed <details> hides its content with content-visibility, which keeps the boxes.
    if (!element.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const style = getComputedStyle(element);
    if (style.visibility === "hidden" || Number(style.opacity) === 0) return false;
    return !is_hidden_by_tree(element);
  };

  /** The right edge of what an element holds: its text and child boxes, without its pseudo-elements. */
  const contents_right = (element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    return range.getBoundingClientRect().right;
  };

  const own_text = (element) =>
    [...element.childNodes]
      .filter((node) => node.nodeType === Node.TEXT_NODE)
      .map((node) => node.textContent ?? "")
      .join("")
      .trim();

  // Computed colours may be oklch() or color(srgb …); a 1 px canvas turns any of them into sRGB.
  const swatch = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const parsed_colours = new Map();
  const parse_rgba = (value) => {
    const known = parsed_colours.get(value);
    if (known !== undefined) return known;
    let colour = null;
    const match = value.match(/^rgba?\(([^)]+)\)$/);
    if (match) {
      const parts = match[1]
        .split(/[\s,/]+/)
        .filter(Boolean)
        .map(Number);
      colour = { r: parts[0], g: parts[1], b: parts[2], a: parts.length > 3 ? parts[3] : 1 };
    } else if (value && value !== "transparent" && swatch) {
      swatch.clearRect(0, 0, 1, 1);
      swatch.fillStyle = value;
      swatch.fillRect(0, 0, 1, 1);
      const [r, g, b, alpha] = swatch.getImageData(0, 0, 1, 1).data;
      colour = alpha === 0 ? { r: 0, g: 0, b: 0, a: 0 } : { r, g, b, a: alpha / 255 };
    }
    parsed_colours.set(value, colour);
    return colour;
  };

  const luminance = ({ r, g, b }) => {
    const channel = (value) => {
      const scaled = value / 255;
      return scaled <= 0.03928 ? scaled / 12.92 : ((scaled + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
  };

  const contrast = (first, second) => {
    const [high, low] = [luminance(first), luminance(second)].sort((a, b) => b - a);
    return (high + 0.05) / (low + 0.05);
  };

  /** The opaque colour behind `element`, or null where an image, gradient or canvas paints it. */
  const backdrop = (element) => {
    let colour = { r: 0, g: 0, b: 0, a: 0 };
    const layers = [];
    for (let node = element; node; node = node.parentElement) {
      const style = getComputedStyle(node);
      // A gradient here is decoration (a rule or a fade at an edge); an image is unknown paint.
      if (/url\(/.test(style.backgroundImage)) return null;
      const fill = parse_rgba(style.backgroundColor);
      if (fill && fill.a > 0) {
        layers.push(fill);
        if (fill.a >= 1) break;
      }
    }
    const page_fill = parse_rgba(getComputedStyle(html).backgroundColor);
    const base = page_fill && page_fill.a >= 1 ? page_fill : { r: 255, g: 255, b: 255, a: 1 };
    colour = base;
    for (const layer of layers.reverse())
      colour = {
        r: layer.r * layer.a + colour.r * (1 - layer.a),
        g: layer.g * layer.a + colour.g * (1 - layer.a),
        b: layer.b * layer.a + colour.b * (1 - layer.a),
        a: 1,
      };
    return colour;
  };

  const CONTROLS =
    "a[href], button, input:not([type=hidden]), select, textarea, summary, [role=button], [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=tab], [role=option], [role=checkbox], [role=radio], [role=switch], [role=combobox], [role=treeitem], [role=slider], [role=spinbutton]";

  const is_inline_link = (element) => {
    if (element.closest("pre, code")) return true;
    if (element.tagName !== "A") return false;
    const parent = element.parentElement;
    if (!parent) return false;
    const parent_text = parent.textContent?.trim() ?? "";
    return parent_text.length > (element.textContent?.trim().length ?? 0) + 2;
  };

  /**
   * The floating layers: an open menu, list, popover or dialog lies over the
   * controls outside it by design, so only controls in one layer can overlap.
   */
  const LAYERS =
    "[role=menu], [role=listbox], [role=dialog], dialog, [popover], .sheetwrite-dropdown, .sheetwrite-context-menu, .sheetwrite-popover, .sheetwrite-panel, .sheetwrite-ribbon-popup";
  const ROWS =
    "li, tr, [role=row], [role=option], [role=listitem], [role=menuitem], [role=treeitem], .sheetwrite-row, .sheetwrite-panel-check";
  /**
   * Controls whose label is one line by design. A card that is a button is
   * not one, and a large ribbon button breaks its name over two lines, as
   * Excel's does.
   */
  const ONE_LINE =
    ":is(button, [role=tab], [role=radio], [role=switch], .sheetwrite-segment):not(.sheetwrite-ribbon-button)";
  /**
   * A card that is a button: a list item's whole content (a choice, a step),
   * or a button whose label stacks parts (a name over its formula). Its
   * label takes the lines its card gives it.
   */
  const is_card = (element) =>
    element.matches("li > :only-child") ||
    [...element.children].filter(
      (part) => part.textContent?.trim() && getComputedStyle(part).display !== "inline",
    ).length > 1;
  const MAX_LABEL_CHARS = 40;
  /** Rounding and a font's overshoot move a box this far without a layout fault. */
  const OVERFLOW_SLACK_PX = 1.5;
  /** Nearer than this to an edge reads as touching it. */
  const EDGE_GAP_PX = 2;
  /** A line box narrower than this holds no ink. */
  const INK_MIN_PX = 0.5;
  /** A one-line control this tall holds far more room than its label needs. */
  const TALL_CONTROL_PX = 72;
  /**
   * An overlay as tall as the window that leaves less than this share of its
   * width beside itself shows a sliver of page, not a backdrop.
   */
  const SLIVER_SHARE = 0.25;
  /** How far, in ems, a font's content area may run past the glyphs it holds. */
  const CONTENT_OVERHANG = 0.2;
  /**
   * A selected tab (the active sheet's) shows at least this many characters
   * of its name, or all of it when shorter.
   */
  const TAB_NAME_MIN_CHARS = 8;
  /** Headings, labels, buttons and menu items: text a reader needs whole. */
  const LABELS = `${CONTROLS}, th, label, legend, summary, [role=columnheader], [role=heading], h1, h2, h3, h4, h5, h6`;
  /** Rows of user data, which may be longer than any row can show. */
  const USER_DATA = "td, [role=gridcell], [role=option], .sheetwrite-row";
  /** Whether `element` is laid out in a fixed layer: the window, not the page, holds it. */
  const in_fixed_layer = (element) => {
    for (let node = element; node && node !== html; node = node.parentElement) {
      if (node.matches(":modal, :popover-open") || getComputedStyle(node).position === "fixed")
        return true;
    }
    return false;
  };

  /** The shown text nodes under `element` that lay out in its flow, each with its line boxes. */
  const flow_texts = (element) => {
    const texts = [];
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!node.textContent?.trim()) continue;
      let out_of_flow = false;
      for (let up = node.parentElement; up && up !== element; up = up.parentElement) {
        const up_style = getComputedStyle(up);
        if (
          /absolute|fixed/.test(up_style.position) ||
          up_style.visibility === "hidden" ||
          up_style.display === "none" ||
          /auto|scroll|hidden|clip/.test(up_style.overflowY)
        ) {
          out_of_flow = true;
          break;
        }
      }
      if (out_of_flow) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const lines = [...range.getClientRects()].filter((line) => line.width > INK_MIN_PX);
      if (lines.length) texts.push(lines);
    }
    return texts;
  };

  const elements = [...root.querySelectorAll("*")];
  const seen_controls = [];
  for (const element of elements) {
    if (element instanceof SVGElement && element.tagName !== "svg") continue;
    const box = element.getBoundingClientRect();
    if (!is_shown(element, box)) continue;
    const lineage = ancestry(element, box);
    if (lineage.clipped) continue;
    const style = getComputedStyle(element);
    const text = own_text(element);
    const is_field = element.matches("input, textarea, select");

    if (text || is_field) {
      const clips_x = /hidden|clip/.test(style.overflowX);
      const clips_y = /hidden|clip/.test(style.overflowY);
      const wider = element.scrollWidth > element.clientWidth + 1 && element.clientWidth > 2;
      const taller = element.scrollHeight > element.clientHeight + 2 && element.clientHeight > 2;
      const ellipsis = style.textOverflow === "ellipsis";
      if (!is_field && wider && clips_x && !ellipsis)
        findings.push({
          check: "clipped-text",
          element: describe(element),
          detail: `${element.scrollWidth} > ${element.clientWidth}`,
        });
      else if (
        !is_field &&
        wider &&
        clips_x &&
        ellipsis &&
        element.matches(
          CONTROLS + ", th, label, [role=columnheader], [role=heading], h1, h2, h3, h4",
        )
      )
        findings.push({
          check: "truncated-label",
          element: describe(element),
          detail: `${element.scrollWidth} > ${element.clientWidth}`,
        });
      else if (
        !is_field &&
        wider &&
        !clips_x &&
        element.matches(CONTROLS + ", th, label, legend") &&
        // The overflow is the text's or a child's, not a positioned `::after`
        // that widens a link's hit area past its box.
        contents_right(element) > box.left + element.clientLeft + element.clientWidth + 1
      )
        findings.push({
          check: "text-spills",
          element: describe(element),
          detail: `${element.scrollWidth} > ${element.clientWidth}`,
        });
      if (
        !is_field &&
        taller &&
        clips_y &&
        style.display !== "inline" &&
        style.whiteSpace !== "nowrap" &&
        !/auto|scroll/.test(style.overflowY) &&
        style.webkitLineClamp === "none"
      )
        findings.push({
          check: "clipped-text-vertical",
          element: describe(element),
          detail: `${element.scrollHeight} > ${element.clientHeight}`,
        });
      // A heading, label, button or menu item cut short by a line clamp.
      if (
        !is_field &&
        taller &&
        style.webkitLineClamp !== "none" &&
        element.matches(LABELS) &&
        !element.closest(USER_DATA)
      )
        findings.push({
          check: "clamped-label",
          element: describe(element),
          detail: `${style.webkitLineClamp} lines, ${element.scrollHeight} > ${element.clientHeight}`,
        });
      // A heading, label, button or menu item whose text a clipping ancestor
      // cuts: part of it shows, part does not. Its own overflow is the checks
      // above; a scroller's edge cuts what scrolls by design, and text hidden
      // whole (a skip link until it has focus) is not cut.
      if (!is_field && element.matches(LABELS) && !element.closest(USER_DATA)) {
        const range = document.createRange();
        range.selectNodeContents(element);
        const ink = range.getBoundingClientRect();
        const shows =
          Math.min(ink.right, lineage.shown_right, innerWidth) >
            Math.max(ink.left, lineage.shown_left, 0) &&
          Math.min(ink.bottom, lineage.shown_bottom, innerHeight) >
            Math.max(ink.top, lineage.shown_top, 0);
        const cut_across =
          !lineage.in_scroller &&
          (ink.left < lineage.shown_left - OVERFLOW_SLACK_PX ||
            ink.right > lineage.shown_right + OVERFLOW_SLACK_PX);
        // A text range spans the font's whole ascent and descent, which a
        // tight line height (a display heading's) runs past; the glyphs sit
        // inside it, so that much may fall under a clip without cutting them.
        const slack_y = Math.max(OVERFLOW_SLACK_PX, CONTENT_OVERHANG * parseFloat(style.fontSize));
        const cut_down =
          !lineage.in_scroller_y &&
          (ink.top < lineage.shown_top - slack_y || ink.bottom > lineage.shown_bottom + slack_y);
        if (ink.width > INK_MIN_PX && shows && (cut_across || cut_down))
          findings.push({
            check: "label-clipped",
            element: describe(element),
            detail: `${Math.round(ink.left)}..${Math.round(ink.right)} x ${Math.round(ink.top)}..${Math.round(ink.bottom)} shown ${Math.round(lineage.shown_left)}..${Math.round(lineage.shown_right)} x ${Math.round(lineage.shown_top)}..${Math.round(lineage.shown_bottom)}`,
          });
      }
    }

    // Text, a picture or a drawing that the window's edge cuts: part of it is
    // on screen, part past the edge, and no scroller says more follows.
    // Controls have their own check (control-off-screen). Past the top or
    // bottom counts only in a fixed layer; the page scrolls there otherwise.
    if ((text || element.matches("img, svg, canvas, video")) && !element.matches(CONTROLS)) {
      const page = ancestry(element, box, { page_clips: false });
      const fixed = in_fixed_layer(element);
      const on_screen =
        page.shown_right > 0 &&
        page.shown_left < innerWidth &&
        page.shown_bottom > 0 &&
        page.shown_top < innerHeight;
      const past_side = page.shown_left < -1 || page.shown_right > innerWidth + 1;
      const past_end = fixed && (page.shown_top < -1 || page.shown_bottom > innerHeight + 1);
      if (!page.clipped && !page.in_scroller && on_screen && (past_side || past_end))
        findings.push({
          check: "cut-by-window",
          element: describe(element),
          detail: `${Math.round(page.shown_left)}..${Math.round(page.shown_right)} x ${Math.round(page.shown_top)}..${Math.round(page.shown_bottom)} of ${innerWidth}x${innerHeight}`,
        });
    }

    if (
      text &&
      !element.closest("[disabled], [aria-disabled='true']") &&
      element.tagName !== "OPTION"
    ) {
      const fore = parse_rgba(style.color);
      const back = backdrop(element);
      if (fore && back && fore.a > 0.5) {
        const blended = {
          r: fore.r * fore.a + back.r * (1 - fore.a),
          g: fore.g * fore.a + back.g * (1 - fore.a),
          b: fore.b * fore.a + back.b * (1 - fore.a),
        };
        const ratio = contrast(blended, back);
        if (ratio < min_contrast)
          findings.push({
            check: "low-contrast",
            element: describe(element),
            detail: `${ratio.toFixed(2)} ${style.color} on rgb(${back.r | 0},${back.g | 0},${back.b | 0})`,
          });
        else if (ratio < body_contrast && parseFloat(style.fontSize) < 18.5)
          findings.push({
            check: "contrast<4.5",
            element: describe(element),
            detail: `${ratio.toFixed(2)} ${style.color} on rgb(${back.r | 0},${back.g | 0},${back.b | 0})`,
          });
      }
    }

    if (
      theme === "dark" &&
      box.width * box.height > 20_000 &&
      !element.matches("img, video, canvas, picture, svg, iframe")
    ) {
      const fill = parse_rgba(style.backgroundColor);
      // A filled control (a primary button) is not a surface, and a dialog's
      // preview of the cell's own colours is the document's, not the theme's.
      if (
        fill &&
        fill.a >= 0.9 &&
        luminance(fill) > 0.6 &&
        !element.matches(CONTROLS) &&
        !element.closest(
          "[data-theme='light'], .sheetwrite-chart, figure, .sheetwrite-dialog-preview",
        )
      )
        findings.push({
          check: "light-surface-in-dark",
          element: describe(element),
          detail: `${style.backgroundColor} ${Math.round(box.width)}x${Math.round(box.height)}`,
        });
    }

    // A row or control is at least as tall as the text it holds: a list that
    // runs out of room scrolls, and never squeezes its rows.
    if (
      element.matches(`${ROWS}, ${CONTROLS}`) &&
      !is_field &&
      !/auto|scroll/.test(style.overflowY) &&
      style.display !== "inline" &&
      style.display !== "contents"
    ) {
      const texts = flow_texts(element);
      // Its text's lines and the boxes of its children in the flow.
      const content = texts.flat();
      if (!/hidden|clip/.test(style.overflowY))
        for (const child of element.children) {
          const child_style = getComputedStyle(child);
          if (/absolute|fixed/.test(child_style.position) || child_style.display === "contents")
            continue;
          const child_box = child.getBoundingClientRect();
          if (is_shown(child, child_box)) content.push(child_box);
        }
      if (content.length) {
        const top = Math.min(...content.map((part) => part.top));
        const bottom = Math.max(...content.map((part) => part.bottom));
        if (top < box.top - OVERFLOW_SLACK_PX || bottom > box.bottom + OVERFLOW_SLACK_PX)
          findings.push({
            check: "shorter-than-content",
            element: describe(element),
            detail: `${box.height.toFixed(1)} tall, content ${(bottom - top).toFixed(1)}`,
          });
      }
      if (
        element.matches(ONE_LINE) &&
        !is_card(element) &&
        (element.textContent?.trim().length ?? 0) <= MAX_LABEL_CHARS
      ) {
        const wrapped = texts.some(
          (text) => new Set(text.map((line) => Math.round(line.top))).size > 1,
        );
        if (wrapped)
          findings.push({
            check: "label-wraps",
            element: describe(element),
            detail: `${Math.round(box.width)}x${Math.round(box.height)}`,
          });
        // A label in a vertical writing mode runs down its control, so the
        // control is as tall as its line, not taller than its label.
        else if (
          texts.length === 1 &&
          box.height > TALL_CONTROL_PX &&
          style.writingMode.startsWith("horizontal")
        )
          findings.push({
            check: "control-taller-than-label",
            element: describe(element),
            detail: `${Math.round(box.width)}x${Math.round(box.height)}`,
          });
      }
    }

    // Rows that follow each other in a list do not overlap.
    const next = element.nextElementSibling;
    if (next && element.matches(ROWS) && next.matches(ROWS)) {
      const next_box = next.getBoundingClientRect();
      const across = Math.min(box.right, next_box.right) - Math.max(box.left, next_box.left);
      const down = Math.min(box.bottom, next_box.bottom) - Math.max(box.top, next_box.top);
      if (is_shown(next, next_box) && across > EDGE_GAP_PX && down > OVERFLOW_SLACK_PX)
        findings.push({
          check: "rows-overlap",
          element: `${describe(element)} / ${describe(next)}`,
          detail: `${down.toFixed(1)} of ${box.height.toFixed(1)}`,
        });
    }

    // A sideways scroller's first screen does not end inside a control, which
    // would show a sliver of it with no sign that more follows.
    if (
      /auto|scroll/.test(style.overflowX) &&
      element.scrollWidth > element.clientWidth + 1 &&
      element.scrollLeft === 0 &&
      element !== html &&
      element !== document.body &&
      // A code block or a wide table scrolls as a whole, and a reader expects it to.
      !element.matches("pre, code") &&
      element.querySelector("table") === null &&
      // Buttons that scroll the strip say that more follows.
      !element.parentElement?.querySelector("[class*=scroll]:is(button, [role=button])") &&
      // So does a faded edge: the site marks a scroller's end that hides items
      // with `data-more` ("end", or "start end"), and the stylesheet fades it.
      !(element.dataset.more ?? "").split(" ").includes("end")
    ) {
      const edge = box.left + element.clientLeft + element.clientWidth;
      for (const control of element.querySelectorAll(CONTROLS)) {
        const control_box = control.getBoundingClientRect();
        if (
          control_box.height <= 1 ||
          control_box.left > edge - EDGE_GAP_PX ||
          control_box.right < edge + EDGE_GAP_PX
        )
          continue;
        findings.push({
          check: "scroller-cuts-control",
          element: describe(control),
          detail: `${Math.round(edge - control_box.left)} of ${Math.round(control_box.width)} shown in ${describe(element)}`,
        });
        break;
      }
    }

    // Text is not flush against the window's edge.
    if (text && !scope && style.display !== "inline") {
      const inked = [...element.childNodes]
        .filter((node) => node.nodeType === Node.TEXT_NODE && node.textContent?.trim())
        .flatMap((node) => {
          const range = document.createRange();
          range.selectNodeContents(node);
          return [...range.getClientRects()].filter((line) => line.width > INK_MIN_PX);
        });
      if (
        inked.some(
          (line) =>
            line.bottom > 0 &&
            line.top < innerHeight &&
            ((Math.max(line.left, lineage.shown_left) < EDGE_GAP_PX && line.right > 0) ||
              (Math.min(line.right, lineage.shown_right) > innerWidth - EDGE_GAP_PX &&
                line.left < innerWidth)),
        ) &&
        !lineage.in_scroller
      )
        findings.push({
          check: "text-at-edge",
          element: describe(element),
          detail: `${Math.round(box.left)}..${Math.round(box.right)} of ${innerWidth}`,
        });
    }

    if (element.matches(CONTROLS) && !element.matches("[role=gridcell], [disabled]")) {
      const in_view =
        box.bottom > 0 && box.top < innerHeight && box.right > 0 && box.left < innerWidth;
      if (touch && !is_inline_link(element)) {
        // A check, radio or switch inside a label is pressed through the label.
        const label = element.matches("input") ? element.closest("label") : null;
        let { left, top, right, bottom } = label ? label.getBoundingClientRect() : box;
        // A transparent positioned pseudo-element extends the hit area: a
        // button's ::before, or a lone check's ::after (its ::before draws the mark).
        // Its insets are against its containing block: the element when it is
        // positioned, else the nearest positioned ancestor (a key chip for its
        // keys button).
        for (const pseudo of label ? [] : ["::before", "::after"]) {
          const extension = getComputedStyle(element, pseudo);
          if (extension.content === "none" || extension.position !== "absolute") continue;
          const holder = style.position === "static" ? element.offsetParent : element;
          const frame = holder === element ? box : holder.getBoundingClientRect();
          const frame_style = holder === element ? style : getComputedStyle(holder);
          left = Math.min(
            left,
            frame.left + parseFloat(frame_style.borderLeftWidth) + parseFloat(extension.left),
          );
          top = Math.min(
            top,
            frame.top + parseFloat(frame_style.borderTopWidth) + parseFloat(extension.top),
          );
          right = Math.max(
            right,
            frame.right - parseFloat(frame_style.borderRightWidth) - parseFloat(extension.right),
          );
          bottom = Math.max(
            bottom,
            frame.bottom - parseFloat(frame_style.borderBottomWidth) - parseFloat(extension.bottom),
          );
        }
        const width = right - left;
        const height = bottom - top;
        if (width < touch_target - 0.5 || height < touch_target - 0.5)
          findings.push({
            check: "touch-target<44",
            element: describe(element),
            detail: `${width.toFixed(1)}x${height.toFixed(1)}`,
          });
      }
      if (in_view) {
        if (
          !lineage.in_scroller &&
          (lineage.shown_right > innerWidth + 1 || lineage.shown_left < -1)
        )
          findings.push({
            check: "control-off-screen",
            element: describe(element),
            detail: `${Math.round(box.left)}..${Math.round(box.right)} of ${innerWidth}`,
          });
        // The middle of the part its scrollers show: a control scrolled half
        // out of a panel or the grid is not covered by what lies past the edge.
        const middle_x = (lineage.shown_left + lineage.shown_right) / 2;
        const middle_y = (lineage.shown_top + lineage.shown_bottom) / 2;
        if (middle_x > 0 && middle_x < innerWidth && middle_y > 0 && middle_y < innerHeight) {
          const hit = document.elementFromPoint(middle_x, middle_y);
          if (hit && !element.contains(hit) && !hit.contains(element)) {
            // A tooltip, a sticky bar over what scrolls under it (the site's
            // header, a sidebar's brand), a modal dialog or a floating layer
            // (an open popup, menu or dialog) covers the controls outside it
            // by design. Inside its own layer, only a sticky bar does (a
            // panel's OK band over the list scrolling under it).
            const layer = hit.closest(
              `.sheetwrite-tooltip, [role=tooltip], dialog.sheetwrite-modal, [aria-modal=true], ${LAYERS}`,
            );
            const cover = layer && !layer.contains(element) ? layer : sticky_of(hit);
            if ((!cover || cover.contains(element)) && !tab_strip_lays(hit, element))
              findings.push({
                check: "control-covered",
                element: describe(element),
                detail: `under ${describe(hit)}`,
              });
          }
        }
        // Overlaps count the shown parts: a control scrolled half under a
        // dialog's foot does not overlap the foot's buttons. An inline link
        // that wraps counts its lines, not the box around them.
        const shown = {
          left: lineage.shown_left,
          right: lineage.shown_right,
          top: lineage.shown_top,
          bottom: lineage.shown_bottom,
        };
        const parts =
          style.display === "inline"
            ? [...element.getClientRects()].map((line) => ({
                left: Math.max(line.left, shown.left),
                right: Math.min(line.right, shown.right),
                top: Math.max(line.top, shown.top),
                bottom: Math.min(line.bottom, shown.bottom),
              }))
            : [shown];
        seen_controls.push({ element, parts, sticky: sticky_of(element) });
      }
    }
  }

  // A selected tab's name is user text, so the truncation checks above pass
  // over it, yet the reader needs it to know where they are: a row may cut it
  // only when it is truly out of room, never to make space for status text
  // or progress beside it, so it never shows less than its first characters.
  for (const tab of root.querySelectorAll("[role=tab][aria-selected=true]")) {
    const tab_box = tab.getBoundingClientRect();
    if (!is_shown(tab, tab_box) || ancestry(tab, tab_box).clipped) continue;
    const holder = [tab, ...tab.querySelectorAll("*")].find(
      (node) =>
        /hidden|clip/.test(getComputedStyle(node).overflowX) &&
        node.scrollWidth > node.clientWidth + 1,
    );
    if (!holder) continue;
    const walker = document.createTreeWalker(holder, NodeFilter.SHOW_TEXT);
    let name = walker.nextNode();
    while (name && !name.textContent?.trim()) name = walker.nextNode();
    if (!name) continue;
    const start = name.textContent.length - name.textContent.trimStart().length;
    const range = document.createRange();
    range.setStart(name, start);
    range.setEnd(name, Math.min(name.textContent.length, start + TAB_NAME_MIN_CHARS));
    const needed = range.getBoundingClientRect().width;
    const holder_style = getComputedStyle(holder);
    const room =
      holder.clientWidth -
      parseFloat(holder_style.paddingLeft) -
      parseFloat(holder_style.paddingRight);
    if (room + OVERFLOW_SLACK_PX < needed)
      findings.push({
        check: "active-tab-cut",
        element: describe(tab),
        detail: `${Math.round(room)} of ${Math.round(needed)} px for "${range.toString()}"`,
      });
  }

  // An open overlay as tall as the window (a drawer, a side panel) covers
  // its width or leaves a backdrop a reader takes for one; a strip of dimmed
  // page beside it, words cut at its edge, reads as broken. A sheet from the
  // bottom that leaves the page's top above it is a known shape, not this.
  for (const overlay of document.querySelectorAll("dialog, [popover], [aria-modal=true]")) {
    if (!overlay.matches(":modal, :popover-open, [aria-modal=true]")) continue;
    const frame = overlay.getBoundingClientRect();
    if (!is_shown(overlay, frame)) continue;
    const full_height = frame.top <= EDGE_GAP_PX && frame.bottom >= innerHeight - EDGE_GAP_PX;
    if (!full_height) continue;
    const strips = [
      ["left", frame.left],
      ["right", innerWidth - frame.right],
    ];
    for (const [side, strip] of strips)
      if (strip > EDGE_GAP_PX && strip < SLIVER_SHARE * innerWidth)
        findings.push({
          check: "overlay-sliver",
          element: describe(overlay),
          detail: `${Math.round(strip)} px of page on the ${side} of ${innerWidth}`,
        });
  }

  for (let first = 0; first < seen_controls.length; first++) {
    const a = seen_controls[first];
    for (let second = first + 1; second < seen_controls.length; second++) {
      const b = seen_controls[second];
      if (a.element.contains(b.element) || b.element.contains(a.element)) continue;
      if (a.sticky !== b.sticky) continue;
      if (a.element.closest(LAYERS) !== b.element.closest(LAYERS)) continue;
      if (tab_strip_pair(a.element, b.element)) continue;
      let width = 0;
      let height = 0;
      for (const one of a.parts)
        for (const other of b.parts) {
          const across = Math.min(one.right, other.right) - Math.max(one.left, other.left);
          const down = Math.min(one.bottom, other.bottom) - Math.max(one.top, other.top);
          if (across > 2 && down > 2 && across * down > width * height) {
            width = across;
            height = down;
          }
        }
      if (width > 0)
        findings.push({
          check: "controls-overlap",
          element: `${describe(a.element)} / ${describe(b.element)}`,
          detail: `${width.toFixed(1)}x${height.toFixed(1)}`,
        });
    }
  }
  return findings;
}

/**
 * The page's style rules that paint a `:hover` look outside
 * `@media (hover: hover)` (or `any-hover`). A touch screen keeps `:hover` on
 * what was tapped, so such a look sticks after the tap. Runs inside the page.
 */
function hover_rule_checks({ max_selector }) {
  const findings = [];
  const gates = (rule) =>
    /\((any-)?hover:\s*hover\)/.test(rule.conditionText ?? rule.media.mediaText);
  const walk = (rules, gated, sheet) => {
    for (const rule of rules) {
      const inside = gated || (rule instanceof CSSMediaRule && gates(rule));
      if (rule instanceof CSSStyleRule && !inside && rule.selectorText.includes(":hover"))
        findings.push({
          check: "hover-not-gated",
          element: rule.selectorText.replace(/\s+/g, " ").slice(0, max_selector),
          detail: sheet,
        });
      if (rule.cssRules) walk(rule.cssRules, inside, sheet);
    }
  };
  for (const sheet of document.styleSheets) {
    const url = sheet.href ? new URL(sheet.href) : null;
    // A page cannot read another origin's rules; the site serves its own.
    if (url && url.origin !== location.origin) continue;
    walk(sheet.cssRules, false, url ? url.pathname : "inline");
  }
  return findings;
}

export async function run_checks(page, { touch, theme, scope }) {
  const hover_rules = scope
    ? []
    : await page.evaluate(hover_rule_checks, { max_selector: MAX_SELECTOR_CHARS });
  const layout = await page.evaluate(layout_checks, {
    touch,
    theme,
    scope: scope ?? null,
    min_contrast: MIN_CONTRAST,
    body_contrast: BODY_CONTRAST,
    touch_target: TOUCH_TARGET_PX,
  });
  const alignment = await page.evaluate(alignment_checks, {
    scope: scope ?? null,
    slack_px: ALIGN_SLACK_PX,
    max_stray_indent_px: MAX_STRAY_INDENT_PX,
    max_inline_item_px: MAX_INLINE_ITEM_PX,
  });
  return [...hover_rules, ...layout, ...alignment];
}

/** Appends one capture's record to the phase's JSONL log. */
export function record(phase, entry) {
  const file = join(OUT, `${phase}.jsonl`);
  mkdirSync(dirname(file), { recursive: true });
  appendFileSync(file, JSON.stringify(entry) + "\n");
}

export function image_path(phase, surface, state, theme, width, engine, extension) {
  const file = join(OUT, phase, surface, `${state}-${theme}-${width}-${engine}.${extension}`);
  mkdirSync(dirname(file), { recursive: true });
  return file;
}

/** How long a page may take to answer a script; a frozen one never does. */
const ANSWER_LIMIT_MS = 20_000;

/** Settles as `answer` does, or fails when the page takes too long: Playwright waits for a frozen page without end. */
export async function answer_in_time(answer) {
  let timer;
  const limit = new Promise((_, reject) => {
    timer = setTimeout(() => {
      const seconds = ANSWER_LIMIT_MS / 1_000;
      reject(new Error(`the page is frozen: its scripts gave no answer within ${seconds} s`));
    }, ANSWER_LIMIT_MS);
  });

  try {
    return await Promise.race([answer, limit]);
  } finally {
    clearTimeout(timer);
  }
}

/** Two animation frames, so the last change has laid out and painted. */
export function next_frames(page) {
  return page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
}
