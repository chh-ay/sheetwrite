/**
 * Page-wide behaviour of rendered code blocks, installed once per page by the
 * islands client (islands/client.tsx).
 *
 * - A code block wider than its column becomes a focusable region, so a
 *   keyboard can scroll it.
 * - A code block is one Tab stop: arrow keys move focus between its symbols
 *   and the block remembers the last one (see `roving-code-focus.ts`).
 * - A name in code explains itself (see `code-explanations.ts`).
 */

import { installCodeExplanations } from "./code-explanations.js";
import { CODE_SYMBOL_CLASSES } from "./roving-code-focus.js";

const CODE_BLOCK_SELECTOR = ".expressive-code pre";
const CODE_SYMBOL_SELECTOR = CODE_SYMBOL_CLASSES.map((name) => `.${name}`).join(", ");

let uninstall_enhancements: (() => void) | null = null;

/** Makes `symbol` its block's one Tab stop. */
function move_tab_stop(symbols: readonly HTMLElement[], symbol: HTMLElement): void {
  for (const other of symbols) other.tabIndex = other === symbol ? 0 : -1;
}

function code_symbols_of(block: Element): HTMLElement[] {
  return [...block.querySelectorAll<HTMLElement>(CODE_SYMBOL_SELECTOR)];
}

/** The symbol an arrow key moves to: next/previous, first/last, or none. */
function arrow_target(key: string, symbols: readonly HTMLElement[], index: number) {
  if (key === "ArrowRight" || key === "ArrowDown") return symbols[index + 1];
  if (key === "ArrowLeft" || key === "ArrowUp") return symbols[index - 1];
  if (key === "Home") return symbols[0];
  if (key === "End") return symbols.at(-1);
  return undefined;
}

function handle_symbol_key_down(event: KeyboardEvent): void {
  if (!(event.target instanceof HTMLElement) || !event.target.matches(CODE_SYMBOL_SELECTOR)) return;
  const block = event.target.closest("pre");
  if (block === null) return;
  const symbols = code_symbols_of(block);
  const next = arrow_target(event.key, symbols, symbols.indexOf(event.target));
  if (next === undefined) return;
  event.preventDefault();
  move_tab_stop(symbols, next);
  next.focus();
}

/** A symbol focused by pointer becomes the block's Tab stop, so Tab resumes there. */
function handle_symbol_focus(event: FocusEvent): void {
  if (!(event.target instanceof HTMLElement) || !event.target.matches(CODE_SYMBOL_SELECTOR)) return;
  const block = event.target.closest("pre");
  if (block !== null && event.target.tabIndex !== 0)
    move_tab_stop(code_symbols_of(block), event.target);
}

function install_roving_code_focus(): () => void {
  document.addEventListener("keydown", handle_symbol_key_down);
  document.addEventListener("focusin", handle_symbol_focus);
  return () => {
    document.removeEventListener("keydown", handle_symbol_key_down);
    document.removeEventListener("focusin", handle_symbol_focus);
  };
}

/** A code block that scrolls sideways is a focusable region, so keyboards can scroll it. */
function synchronize_code_block_focus(pre: HTMLPreElement): void {
  if (pre.scrollWidth > pre.clientWidth) {
    pre.tabIndex = 0;
    pre.setAttribute("role", "region");
  } else {
    pre.removeAttribute("tabindex");
    pre.removeAttribute("role");
  }
}

function observe_code_blocks(root: ParentNode, observer: ResizeObserver): void {
  for (const pre of root.querySelectorAll<HTMLPreElement>(CODE_BLOCK_SELECTOR)) {
    observer.observe(pre);
    synchronize_code_block_focus(pre);
  }
}

function unobserve_code_blocks(root: Element, observer: ResizeObserver): void {
  if (root.matches(CODE_BLOCK_SELECTOR)) observer.unobserve(root);
  for (const pre of root.querySelectorAll(CODE_BLOCK_SELECTOR)) observer.unobserve(pre);
}

function install_code_block_focus(): () => void {
  const resize_observer = new ResizeObserver((entries) => {
    for (const entry of entries) {
      if (entry.target instanceof HTMLPreElement) synchronize_code_block_focus(entry.target);
    }
  });
  observe_code_blocks(document, resize_observer);

  const mutation_observer = new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (node instanceof Element) observe_code_blocks(node, resize_observer);
      }
      // A route change removes code blocks; stop watching their size so the
      // observer does not keep them alive.
      for (const node of record.removedNodes) {
        if (node instanceof Element) unobserve_code_blocks(node, resize_observer);
      }
    }
  });
  mutation_observer.observe(document.body, { childList: true, subtree: true });

  return () => {
    mutation_observer.disconnect();
    resize_observer.disconnect();
  };
}

/**
 * Installs the page-wide code behaviour. Returns the uninstaller; a second
 * call while installed is a no-op that returns a no-op.
 */
export function initializeCodeEnhancements(): () => void {
  if (uninstall_enhancements !== null) return () => {};
  const uninstall_code_block_focus = install_code_block_focus();
  const uninstall_roving = install_roving_code_focus();
  const uninstall_explanations = installCodeExplanations();
  uninstall_enhancements = () => {
    uninstall_explanations();
    uninstall_roving();
    uninstall_code_block_focus();
    uninstall_enhancements = null;
  };
  return uninstall_enhancements;
}
