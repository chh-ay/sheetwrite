/**
 * Expressive Code's copy button dims its inner fill with rules such as
 * `.copy button:hover div`. A rule ending in a bare `div` after a state
 * pseudo-class makes the browser restyle every `div` under any element whose
 * hover or active state changes, which is each line of a code block when the
 * pointer enters it. The rewrite below moves those states onto a custom
 * property on the button, which only the button's own fill inherits.
 */

/** The custom property that carries the copy button's fill opacity. */
const FILL_OPACITY_PROPERTY = "--sw-copy-fill-opacity";
/** A rule that styles the copy button's `div` from a button state. */
const STATE_RULE = /([^{}]*\.copy button:(?:hover|focus|active)[^{}]*?)\{([^{}]*)\}/g;
/** The copy button's resting fill rule, whose opacity is the idle value. */
const IDLE_RULE = /\.copy button div\s*\{[^{}]*?opacity\s*:\s*([^;}]+)/;

/** Drops a trailing ` div` from each selector in a selector list. */
function without_div_subject(selectors: string): string | null {
  const list = selectors.split(",");
  if (!list.every((selector) => /\sdiv\s*$/.test(selector))) return null;
  return list.map((selector) => selector.replace(/\s+div\s*$/, "")).join(",");
}

/**
 * Rewrites Expressive Code's base styles so the copy button's hover, focus
 * and active fill reach only the button's own fill. Throws when the styles no
 * longer contain the rules this expects, so an Expressive Code upgrade that
 * changes them is noticed.
 */
export function scopeCopyButtonStates(css: string): string {
  const idle = IDLE_RULE.exec(css)?.[1]?.trim();
  if (idle === undefined) throw new Error("Expressive Code styles have no copy button fill rule");
  let rewritten = 0;
  const scoped = css.replace(STATE_RULE, (rule, selectors: string, body: string) => {
    const button_selectors = without_div_subject(selectors);
    if (button_selectors === null) return rule;
    rewritten += 1;
    return `${button_selectors}{${body.replace(/(^|;)\s*opacity\s*:/g, `$1${FILL_OPACITY_PROPERTY}:`)}}`;
  });
  if (rewritten === 0) throw new Error("Expressive Code styles have no copy button state rules");
  return `${scoped}\n.expressive-code .copy button div{opacity:var(${FILL_OPACITY_PROPERTY},${idle})}`;
}

/** The index of the `}` that closes the block opened at `open`. */
function block_end(css: string, open: number): number {
  let depth = 0;
  for (let index = open; index < css.length; index++) {
    if (css[index] === "{") depth++;
    else if (css[index] === "}" && --depth === 0) return index;
  }
  throw new Error("Expressive Code styles have an unclosed block");
}

/** A selector list's selectors, split at its top-level commas. */
function selector_list(selectors: string): string[] {
  const list: string[] = [];
  let [depth, start] = [0, 0];
  for (let index = 0; index < selectors.length; index++) {
    const char = selectors[index];
    if (char === "(") depth++;
    else if (char === ")") depth--;
    else if (char === "," && depth === 0) {
      list.push(selectors.slice(start, index));
      start = index + 1;
    }
  }
  list.push(selectors.slice(start));
  return list;
}

/**
 * Moves Expressive Code's top-level hover looks (the code's scrollbar thumb,
 * the copy button) into `@media (hover: hover)`: a touch screen keeps `:hover`
 * on what was tapped, so they would stick. A rule that also names another
 * state, such as the copy button's keyboard focus, keeps that one where it
 * was. Rules already inside an at-rule are left as they are.
 */
export function gateHoverRules(css: string): string {
  let gated = "";
  let index = 0;
  for (let open = css.indexOf("{"); open >= 0; open = css.indexOf("{", index)) {
    const close = block_end(css, open);
    const prelude = css.slice(index, open);
    const body = css.slice(open + 1, close);
    const selectors = selector_list(prelude.trim());
    const hover = selectors.filter((selector) => selector.includes(":hover"));
    if (prelude.trimStart().startsWith("@") || hover.length === 0) {
      gated += css.slice(index, close + 1);
    } else {
      const other = selectors.filter((selector) => !selector.includes(":hover"));
      if (other.length > 0) gated += `${other.join(",")}{${body}}`;
      gated += `@media (hover: hover){${hover.join(",")}{${body}}}`;
    }
    index = close + 1;
  }
  return gated + css.slice(index);
}
