// Shared parts of the UI sweep (README.md here): browser contexts for each
// combination, the in-page layout checks and the capture record.
import { mkdirSync, appendFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/** The checkout whose built docs the sweep reads; its `node_modules` supply Playwright. */
export const CHECKOUT =
  process.env.SWEEP_CHECKOUT ?? fileURLToPath(new URL("../../", import.meta.url));
/** The docs server: run.mjs starts `scripts/serve-docs.ts` on this port. */
export const SWEEP_PORT = Number(process.env.SWEEP_PORT ?? 4790);
export const SITE = process.env.SWEEP_SITE ?? `http://127.0.0.1:${SWEEP_PORT}`;
export const OUT = process.env.SWEEP_OUT ?? join(CHECKOUT, "test-results/ui-sweep");

const require_from_checkout = createRequire(join(CHECKOUT, "package.json"));
const playwright = require_from_checkout("@playwright/test");

/** A finger's target on a coarse pointer, as `--sheetwrite-target-coarse` defaults it. */
export const TOUCH_TARGET_PX = 44;
/** Contrast below this is unreadable for any text size (WCAG large-text AA). */
export const MIN_CONTRAST = 3;
/** Contrast below this fails WCAG AA for body text. */
export const BODY_CONTRAST = 4.5;

export const WIDTHS = {
  390: { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true },
  768: { viewport: { width: 768, height: 1024 } },
  1440: { viewport: { width: 1440, height: 900 } },
};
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
export function layout_checks({ touch, theme, scope, min_contrast, body_contrast, touch_target }) {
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

  const is_hidden_by_tree = (element) =>
    element.closest("[hidden], [aria-hidden='true'], [inert], template, noscript") !== null;

  /** Whether an ancestor that clips its overflow hides `box` entirely, and whether one scrolls sideways. */
  const ancestry = (element, box) => {
    let in_scroller = false;
    for (let node = element.parentElement; node && node !== html; node = node.parentElement) {
      const style = getComputedStyle(node);
      if (style.overflowX === "visible" && style.overflowY === "visible") continue;
      if (/auto|scroll/.test(style.overflowX)) in_scroller = true;
      const clip = node.getBoundingClientRect();
      const width = Math.min(clip.right, box.right) - Math.max(clip.left, box.left);
      const height = Math.min(clip.bottom, box.bottom) - Math.max(clip.top, box.top);
      if (width <= 1 || height <= 1) return { clipped: true, in_scroller };
    }
    return { clipped: false, in_scroller };
  };

  const is_shown = (element, box) => {
    if (box.width <= 1 || box.height <= 1) return false;
    // A closed <details> hides its content with content-visibility, which keeps the boxes.
    if (!element.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return false;
    const style = getComputedStyle(element);
    if (style.visibility === "hidden" || Number(style.opacity) === 0) return false;
    return !is_hidden_by_tree(element);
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
      else if (!is_field && wider && !clips_x && element.matches(CONTROLS + ", th, label, legend"))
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
      if (
        fill &&
        fill.a >= 0.9 &&
        luminance(fill) > 0.6 &&
        !element.closest("[data-theme='light'], .sheetwrite-chart, figure")
      )
        findings.push({
          check: "light-surface-in-dark",
          element: describe(element),
          detail: `${style.backgroundColor} ${Math.round(box.width)}x${Math.round(box.height)}`,
        });
    }

    if (element.matches(CONTROLS) && !element.matches("[role=gridcell], [disabled]")) {
      const in_view =
        box.bottom > 0 && box.top < innerHeight && box.right > 0 && box.left < innerWidth;
      if (touch && !is_inline_link(element)) {
        let { left, top, right, bottom } = box;
        const before = getComputedStyle(element, "::before");
        if (before.content !== "none" && before.position === "absolute") {
          left = Math.min(
            left,
            box.left + parseFloat(style.borderLeftWidth) + parseFloat(before.left),
          );
          top = Math.min(top, box.top + parseFloat(style.borderTopWidth) + parseFloat(before.top));
          right = Math.max(
            right,
            box.right - parseFloat(style.borderRightWidth) - parseFloat(before.right),
          );
          bottom = Math.max(
            bottom,
            box.bottom - parseFloat(style.borderBottomWidth) - parseFloat(before.bottom),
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
        if (!lineage.in_scroller && (box.right > innerWidth + 1 || box.left < -1))
          findings.push({
            check: "control-off-screen",
            element: describe(element),
            detail: `${Math.round(box.left)}..${Math.round(box.right)} of ${innerWidth}`,
          });
        const middle_x = box.left + box.width / 2;
        const middle_y = box.top + box.height / 2;
        if (middle_x > 0 && middle_x < innerWidth && middle_y > 0 && middle_y < innerHeight) {
          const hit = document.elementFromPoint(middle_x, middle_y);
          if (hit && !element.contains(hit) && !hit.contains(element)) {
            // A tooltip, the site's sticky header over a scrolled showcase, or a
            // modal dialog over the shell covers the controls outside it by design.
            const cover = hit.closest(
              ".sheetwrite-tooltip, [role=tooltip], .sw-header, dialog.sheetwrite-modal, [aria-modal=true]",
            );
            if (!cover || cover.contains(element))
              findings.push({
                check: "control-covered",
                element: describe(element),
                detail: `under ${describe(hit)}`,
              });
          }
        }
        seen_controls.push({ element, box });
      }
    }
  }

  for (let first = 0; first < seen_controls.length; first++) {
    const a = seen_controls[first];
    for (let second = first + 1; second < seen_controls.length; second++) {
      const b = seen_controls[second];
      if (a.element.contains(b.element) || b.element.contains(a.element)) continue;
      if (Boolean(a.element.closest(".sw-header")) !== Boolean(b.element.closest(".sw-header")))
        continue;
      const width = Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left);
      const height = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top);
      if (width > 2 && height > 2)
        findings.push({
          check: "controls-overlap",
          element: `${describe(a.element)} / ${describe(b.element)}`,
          detail: `${width.toFixed(1)}x${height.toFixed(1)}`,
        });
    }
  }
  return findings;
}

export function run_checks(page, { touch, theme, scope }) {
  return page.evaluate(layout_checks, {
    touch,
    theme,
    scope: scope ?? null,
    min_contrast: MIN_CONTRAST,
    body_contrast: BODY_CONTRAST,
    touch_target: TOUCH_TARGET_PX,
  });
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

export function write_json(file, value) {
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, JSON.stringify(value, null, 2));
}

/** Two animation frames, so the last change has laid out and painted. */
export function next_frames(page) {
  return page.evaluate(
    () => new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve))),
  );
}
