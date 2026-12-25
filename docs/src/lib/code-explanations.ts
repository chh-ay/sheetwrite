/**
 * What a name in code means, in two steps.
 *
 * 1. Resting on a name, with the pointer or the keyboard, shows a short note
 *    at the end of its line: nothing is covered and nothing moves.
 * 2. A click, a tap or Enter opens the whole explanation under the line, and
 *    a thin line leads from the name to it. One is open at a time; the same
 *    name, Escape or a click elsewhere closes it.
 *
 * The build puts the note on each name (`aria-description`, so a screen
 * reader hears it too) and each distinct explanation once into the page's
 * `<template>` (code-explanation-store.ts). One set of document listeners
 * serves all pages. A name that is a link still works as one with a modifier
 * key, and without script.
 */

const NAME_SELECTOR = "[data-sw-explains]";
const STORE_SELECTOR = "template.sw-code-explanations";
const EXPLANATION_CLASS = "sw-code-explanation";
const NOTED_ATTRIBUTE = "data-noted";
/** The line that a "Go to … in this code" link led to. */
const GONE_TO_ATTRIBUTE = "data-gone-to";
/** Code with a place of its own for the type of the chosen name; its value is the name chosen first. */
const BESIDE_SELECTOR = "[data-types-beside]";
const PLACE_SELECTOR = "[data-type-place]";

/** Time to cross the gap between two names without the note blinking. */
const LEAVE_MS = 100;
/** The note's distance from the code, in characters: four, or two in a narrow block. */
const NOTE_GAPS_CH = [4, 2] as const;
/** The "+" after the note, and air before the block's edge. */
const NOTE_END_CH = 3;
/** With less room than this right of the name's column, the text starts at the block's edge. */
const LEAD_ROOM_PX = 260;

let noted: HTMLElement | null = null;
let opened: { name: HTMLElement; explanation: HTMLElement } | null = null;
let leave_timer: number | undefined;
let uninstall_listeners: (() => void) | null = null;

const note = document.createElement("span");
note.className = "sw-code-note";
note.ariaHidden = "true";

/** The name at `target`, or null. */
function name_at(target: EventTarget | null): HTMLElement | null {
  return target instanceof Element ? target.closest<HTMLElement>(NAME_SELECTOR) : null;
}

/** The box of the last row of a line's text; a long line can wrap. */
function text_end(line: Element): DOMRect | undefined {
  const range = document.createRange();
  range.selectNodeContents(line.querySelector(".code") ?? line);
  return [...range.getClientRects()].at(-1);
}

/**
 * Puts the note at the end of the name's line; when that line has no room,
 * at the end of the nearest line that has, with the name in front. Returns
 * whether there was room anywhere.
 */
function place_note(name: HTMLElement, block: HTMLElement, text: string): boolean {
  const lines = [...block.querySelectorAll(".ec-line")];
  const own = lines.findIndex((line) => line.contains(name));
  const nearest = lines
    .map((line, index) => ({ line, distance: Math.abs(index - own) }))
    .toSorted((a, b) => a.distance - b.distance);
  const frame = block.getBoundingClientRect();
  for (const { line, distance } of nearest) {
    note.textContent = distance === 0 ? text : `${name.textContent}: ${text}`;
    const end = text_end(line);
    if (end === undefined) continue;
    const width = note.offsetWidth;
    const character = width / note.textContent.length;
    for (const gap of NOTE_GAPS_CH) {
      const left = end.right - frame.left + gap * character;
      if (left + width + NOTE_END_CH * character > block.clientWidth) continue;
      note.style.left = `${left + block.scrollLeft}px`;
      note.style.top = `${end.top - frame.top + end.height / 2}px`;
      return true;
    }
  }
  return false;
}

function hide_note(): void {
  window.clearTimeout(leave_timer);
  noted?.removeAttribute(NOTED_ATTRIBUTE);
  noted = null;
  note.remove();
}

function show_note(name: HTMLElement): void {
  window.clearTimeout(leave_timer);
  if (name === noted) return;
  hide_note();
  noted = name;
  name.setAttribute(NOTED_ATTRIBUTE, "");
  if (name.closest(BESIDE_SELECTOR) !== null) return;
  const block = name.closest("pre");
  const text = name.ariaDescription;
  if (block === null || !text || name === opened?.name) return;
  block.append(note);
  if (!place_note(name, block, text)) note.remove();
}

function close_explanation(): void {
  opened?.name.setAttribute("aria-expanded", "false");
  opened?.explanation.remove();
  opened = null;
}

/** A copy of the explanation that `name` points at, from the page's store. */
function explanation_of(name: HTMLElement): HTMLElement | undefined {
  const id = name.dataset.swExplains ?? "";
  for (const store of document.querySelectorAll<HTMLTemplateElement>(STORE_SELECTOR)) {
    const source = store.content.getElementById(id);
    if (source !== null) return document.importNode(source, true);
  }
  return undefined;
}

/** Shows what `name` is in the place beside its code, where it stays until another name is chosen. */
function choose_beside(name: HTMLElement, beside: Element): void {
  const explanation = explanation_of(name);
  if (explanation === undefined) return;
  for (const other of beside.querySelectorAll(`${NAME_SELECTOR}[aria-expanded="true"]`)) {
    other.setAttribute("aria-expanded", "false");
  }
  explanation.ariaLabel = name.textContent;
  beside.querySelector(PLACE_SELECTOR)?.replaceChildren(explanation);
  name.setAttribute("aria-expanded", "true");
}

/** Fills the places beside code on this page with the name that each one starts with. */
export function showFirstTypes(): void {
  for (const beside of document.querySelectorAll<HTMLElement>(BESIDE_SELECTOR)) {
    const name = Array.from(beside.querySelectorAll<HTMLElement>(NAME_SELECTOR)).find(
      (each) => each.textContent === beside.dataset.typesBeside,
    );
    if (name !== undefined) choose_beside(name, beside);
  }
}

function toggle_explanation(name: HTMLElement): void {
  const beside = name.closest(BESIDE_SELECTOR);
  if (beside !== null) {
    choose_beside(name, beside);
    return;
  }
  const was_open = opened?.name === name;
  const top_before = name.getBoundingClientRect().top;
  close_explanation();
  hide_note();
  const block = name.closest("pre");
  const explanation = was_open ? undefined : explanation_of(name);
  if (block !== null && explanation !== undefined) {
    // A screen reader says which name the group explains.
    explanation.ariaLabel = name.textContent;
    const column = name.getBoundingClientRect().left - block.getBoundingClientRect().left;
    explanation.style.setProperty("--sw-column", `${column}px`);
    explanation.style.setProperty("--sw-shown", `${block.clientWidth}px`);
    explanation.toggleAttribute("data-from-right", block.clientWidth - column < LEAD_ROOM_PX);
    name.closest(".ec-line")?.after(explanation);
    name.setAttribute("aria-expanded", "true");
    opened = { name, explanation };
  }
  // An explanation further up may have closed: the name stays where it was.
  const moved = name.getBoundingClientRect().top - top_before;
  if (moved !== 0) window.scrollBy({ top: moved, behavior: "instant" });
}

function handle_pointer_over(event: PointerEvent): void {
  // A finger can't rest on a name; its tap opens the explanation.
  if (event.pointerType === "touch") return;
  const name = name_at(event.target);
  if (name !== null) show_note(name);
}

function handle_pointer_out(event: PointerEvent): void {
  if (noted === null || name_at(event.target) !== noted) return;
  if (event.relatedTarget instanceof Node && noted.contains(event.relatedTarget)) return;
  window.clearTimeout(leave_timer);
  leave_timer = window.setTimeout(hide_note, LEAVE_MS);
}

function handle_focus_in(event: FocusEvent): void {
  const name = name_at(event.target);
  if (name?.matches(":focus-visible")) show_note(name);
}

function handle_focus_out(event: FocusEvent): void {
  if (name_at(event.target) === noted) hide_note();
}

/** The scroll area that code has to itself, when it doesn't scroll with the page. */
function scroll_pane(line: Element): Element | undefined {
  for (let each = line.parentElement; each !== null; each = each.parentElement) {
    if (each === document.body) return undefined;
    const scrolls = /auto|scroll/.test(getComputedStyle(each).overflowY);
    if (scrolls && each.scrollHeight > each.clientHeight) return each;
  }
  return undefined;
}

/** Leads to the place in this code that declares the name, and marks it until the next click. */
function go_to_declaration(link: HTMLElement): void {
  const [line_index, start = 0, length = 0] = (link.dataset.swGoesTo ?? "").split(":").map(Number);
  const name =
    link
      .closest(BESIDE_SELECTOR)
      ?.querySelector<HTMLElement>(`${NAME_SELECTOR}[aria-expanded="true"]`) ?? opened?.name;
  const line = name?.closest("pre")?.querySelectorAll(".ec-line")[line_index ?? -1];
  if (line === undefined) return;
  close_explanation();
  // Long code on a showcase is folded; the place may be in its hidden part.
  line.closest("[data-folded]")?.querySelector("details")?.setAttribute("open", "");
  line.setAttribute(GONE_TO_ATTRIBUTE, "");
  const code = line.querySelector(".code") ?? line;
  const before = document.createRange();
  before.selectNodeContents(code);
  const declared = [...line.querySelectorAll<HTMLElement>(NAME_SELECTOR)].find((each) => {
    before.setEndBefore(each);
    return before.toString().length === start && each.textContent?.length === length;
  });
  (declared ?? name)?.focus({ preventScroll: true });
  const is_still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const behavior = is_still ? "instant" : "smooth";
  const pane = scroll_pane(line);
  if (pane === undefined) {
    line.scrollIntoView({ block: "center", behavior });
    return;
  }
  const [place, frame] = [line.getBoundingClientRect(), pane.getBoundingClientRect()];
  pane.scrollBy({ top: place.top - frame.top - (frame.height - place.height) / 2, behavior });
}

function handle_click(event: MouseEvent): void {
  document.querySelector(`[${GONE_TO_ATTRIBUTE}]`)?.removeAttribute(GONE_TO_ATTRIBUTE);
  const link =
    event.target instanceof Element ? event.target.closest<HTMLElement>("[data-sw-goes-to]") : null;
  if (link !== null) {
    go_to_declaration(link);
    return;
  }
  const name = name_at(event.target);
  if (name === null) {
    const is_inside =
      event.target instanceof Element && event.target.closest(`.${EXPLANATION_CLASS}`) !== null;
    if (!is_inside) close_explanation();
    return;
  }
  if (event.metaKey || event.ctrlKey || event.shiftKey) return;
  event.preventDefault();
  toggle_explanation(name);
}

function handle_key_down(event: KeyboardEvent): void {
  if (event.key === "Escape" && opened !== null) {
    event.preventDefault();
    const { name, explanation } = opened;
    const had_focus = explanation.contains(document.activeElement);
    close_explanation();
    if (had_focus) name.focus();
    return;
  }
  // A link gets its click from the browser; a name without a page is a button.
  const name = name_at(event.target);
  if (name === null || name !== event.target || name.matches("a")) return;
  if (event.key !== "Enter" && event.key !== " ") return;
  event.preventDefault();
  toggle_explanation(name);
}

/** Installs the listeners. Returns the uninstaller; a second call while installed does nothing. */
export function installCodeExplanations(): () => void {
  if (uninstall_listeners !== null) return () => {};
  const installed = new AbortController();
  const { signal } = installed;
  document.addEventListener("pointerover", handle_pointer_over, { signal });
  document.addEventListener("pointerout", handle_pointer_out, { signal });
  document.addEventListener("focusin", handle_focus_in, { signal });
  document.addEventListener("focusout", handle_focus_out, { signal });
  document.addEventListener("click", handle_click, { signal });
  document.addEventListener("keydown", handle_key_down, { signal });
  uninstall_listeners = () => {
    installed.abort();
    hide_note();
    close_explanation();
    uninstall_listeners = null;
  };
  return uninstall_listeners;
}
