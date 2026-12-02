import { afterEach, beforeAll, beforeEach, describe, expect, it, jest } from "bun:test";

import { expectSame } from "../../../test/expect-same.js";
import { DEFAULT_THEME, GridImpl, initSheetwrite } from "../src/grid.js";
import { NOTE_HOVER_DELAY_MS } from "../src/note-popover.js";
import { SheetwriteStore } from "../src/store.js";
import { installCanvasTestStubs } from "../src/testing.js";
import type { CellAddress } from "../src/types.js";
import { makeColumnarData, makeWorkbook, scrollerOf } from "./fixtures.js";

const NOTED: CellAddress = { sheet: "s1", row: 2, col: 1 };

let restore_stubs: () => void;
let grid: GridImpl | null = null;

beforeAll(async () => {
  await initSheetwrite();
});

beforeEach(() => {
  restore_stubs = installCanvasTestStubs();
  jest.useFakeTimers();
});

afterEach(() => {
  grid?.destroy();
  grid = null;
  jest.useRealTimers();
  restore_stubs();
});

function mount(options: { readOnly?: boolean; secondSheet?: boolean; shownA1?: boolean } = {}): {
  host: HTMLDivElement;
  grid: GridImpl;
} {
  const workbook = makeWorkbook(10);
  const [first] = workbook.sheets;
  if (options.shownA1 && first) {
    first.notes = [
      { addr: { sheet: "s1", row: 0, col: 0 }, text: "Saved as shown", visible: true },
    ];
  }
  if (options.secondSheet && first) workbook.sheets.push({ ...first, id: "s2", name: "Sheet 2" });
  const store = new SheetwriteStore(workbook, makeColumnarData(10));
  const host = document.createElement("div");
  Object.defineProperty(host, "clientWidth", { value: 800, configurable: true });
  Object.defineProperty(host, "clientHeight", { value: 400, configurable: true });
  document.body.appendChild(host);
  grid = new GridImpl(host, { workbook }, store);
  grid.setNote(NOTED, "Check the totals");
  if (options.readOnly) grid.setReadOnly(true);
  return { host, grid };
}

/** Client point at the center of a cell; the test viewport starts at (0, 0). */
function cell_point(addr: CellAddress) {
  const workbook = makeWorkbook(10);
  const columns = workbook.sheets[0]?.columns ?? [];
  let x = DEFAULT_THEME.rowHeaderWidth;
  for (let c = 0; c < addr.col; c++) x += columns[c]?.width ?? 0;
  x += (columns[addr.col]?.width ?? 0) / 2;
  const y =
    DEFAULT_THEME.headerHeight + addr.row * DEFAULT_THEME.rowHeight + DEFAULT_THEME.rowHeight / 2;
  return { clientX: x, clientY: y };
}

function hover(host: HTMLElement, addr: CellAddress): void {
  scrollerOf(host).dispatchEvent(
    new PointerEvent("pointermove", { ...cell_point(addr), pointerType: "mouse", bubbles: true }),
  );
}

function note_card(host: HTMLElement): HTMLElement | null {
  return host.querySelector<HTMLElement>(".sheetwrite-note");
}

function note_editor(host: HTMLElement): HTMLTextAreaElement {
  const editor = host.querySelector(".sheetwrite-note-editor");
  if (!(editor instanceof HTMLTextAreaElement)) throw new Error("expected the note editor");
  return editor;
}

/** The text of each note Show/Hide Note or Show All Notes keeps on screen. */
function shown_notes(host: HTMLElement): (string | null)[] {
  return [...host.querySelectorAll(".sheetwrite-note[data-shown]")].map((card) => card.textContent);
}

function open_editor(target: GridImpl, addr: CellAddress): void {
  target.setSelection({ kind: "cell", addr });
  target.actions.editNote();
}

function press(target: EventTarget, init: KeyboardEventInit): void {
  target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
}

describe("note hover card", () => {
  it("shows the note of the cell under the pointer only after the hover delay", () => {
    const { host } = mount();
    const focused = document.activeElement;

    hover(host, NOTED);
    jest.advanceTimersByTime(NOTE_HOVER_DELAY_MS - 1);
    expectSame(note_card(host), null);

    jest.advanceTimersByTime(1);
    expect(note_card(host)?.textContent).toBe("Check the totals");
    expect(note_card(host)?.getAttribute("role")).toBe("tooltip");
    // The card does not take the focus.
    expectSame(document.activeElement, focused);
  });

  it.each([
    [
      "the pointer leaves the grid",
      (host: HTMLElement) => {
        scrollerOf(host).dispatchEvent(new PointerEvent("pointerleave", { pointerType: "mouse" }));
      },
    ],
    [
      "the grid scrolls",
      (host: HTMLElement) => {
        scrollerOf(host).dispatchEvent(new Event("scroll"));
      },
    ],
    ["the zoom changes", (_host: HTMLElement, target: GridImpl) => target.setZoom(1.5)],
  ] as const)("hides the shown note when %s", (_name, dismiss) => {
    const { host, grid: target } = mount();
    hover(host, NOTED);
    jest.advanceTimersByTime(NOTE_HOVER_DELAY_MS);
    expect(note_card(host) === null).toBe(false);

    dismiss(host, target);

    expectSame(note_card(host), null);
  });
});

describe("note editor", () => {
  it("commits the typed text with Ctrl+Enter as one undoable step", () => {
    const { host, grid: target } = mount();

    open_editor(target, NOTED);
    const editor = note_editor(host);
    expectSame(document.activeElement, editor);
    expect(editor.value).toBe("Check the totals");

    editor.value = "Totals checked";
    press(editor, { key: "Enter", ctrlKey: true });

    expect(target.getNote(NOTED)).toBe("Totals checked");
    expect(host.querySelector(".sheetwrite-note-editor")).toBeNull();
    expectSame(document.activeElement, host);

    target.undo();
    expect(target.getNote(NOTED)).toBe("Check the totals");
  });

  it("deletes the note when the committed text is empty", () => {
    const { host, grid: target } = mount();

    open_editor(target, NOTED);
    const editor = note_editor(host);
    editor.value = "   ";
    press(editor, { key: "Enter", metaKey: true });

    expect(target.getNote(NOTED)).toBeNull();
  });

  it("leaves the note unchanged on Escape and returns focus to the grid", () => {
    const { host, grid: target } = mount();

    open_editor(target, NOTED);
    const editor = note_editor(host);
    editor.value = "Discard this";
    press(editor, { key: "Escape" });

    expect(target.getNote(NOTED)).toBe("Check the totals");
    expect(host.querySelector(".sheetwrite-note-editor")).toBeNull();
    expectSame(document.activeElement, host);
  });

  it("opens on the focus cell when Shift+F2 is pressed", () => {
    const { host, grid: target } = mount();
    target.setSelection({ kind: "cell", addr: NOTED });

    press(host, { key: "F2", shiftKey: true });

    const editor = note_editor(host);
    expect(editor.value).toBe("Check the totals");
    // Named by the cell's A1 reference, as the name box shows it.
    expect(editor.getAttribute("aria-label")).toContain("B3");
    expect(host.querySelector(".sheetwrite-editor")).toBeNull();
  });
});

describe("deleteNote", () => {
  it.each([
    [false, null],
    [true, "Check the totals"],
  ] as const)(
    "removes the focus cell's note unless the grid is read-only (%p)",
    (read_only, note) => {
      const { grid: target } = mount({ readOnly: read_only });
      target.setSelection({ kind: "cell", addr: NOTED });
      target.actions.deleteNote();
      expect(target.getNote(NOTED)).toBe(note);
    },
  );
});

describe("Previous Note and Next Note", () => {
  it("step through the notes by rows and sheets, wrapping at the ends, with the editor open", () => {
    const { host, grid: target } = mount({ secondSheet: true });
    target.setNote({ sheet: "s1", row: 1, col: 2 }, "C2");
    target.setNote({ sheet: "s1", row: 4, col: 0 }, "A5");
    target.setNote({ sheet: "s2", row: 0, col: 1 }, "Sheet 2 B1");
    target.setSelection({ kind: "cell", addr: { sheet: "s1", row: 0, col: 0 } });

    const visited: string[] = [];
    for (let step = 0; step < 5; step += 1) {
      target.actions.nextNote();
      visited.push(note_editor(host).value);
    }
    expect(visited).toEqual(["C2", "Check the totals", "A5", "Sheet 2 B1", "C2"]);
    expect(target.getActiveSheetCell()).toEqual({ sheet: "s1", row: 1, col: 2 });

    target.actions.previousNote();
    expect(note_editor(host).value).toBe("Sheet 2 B1");
    expect(target.getActiveSheetCell()).toEqual({ sheet: "s2", row: 0, col: 1 });
  });
});

describe("Show/Hide Note and Show All Notes", () => {
  it("shows a note saved as shown, and Show/Hide Note saves a note's visibility as one undoable step", () => {
    const { host, grid: target } = mount({ shownA1: true });
    const saved = () =>
      target.store
        .getWorkbook()
        .sheets[0]?.notes?.find(
          (note) => note.addr.row === NOTED.row && note.addr.col === NOTED.col,
        );
    expect(shown_notes(host)).toEqual(["Saved as shown"]);
    target.setSelection({ kind: "cell", addr: NOTED });

    target.actions.showHideNote();
    expect(saved()?.visible).toBe(true);
    expect(shown_notes(host).toSorted()).toEqual(["Check the totals", "Saved as shown"]);
    expect(target.getCommandState("showHideNote").activity).toBe("active");

    target.undo();
    expect(saved()?.visible).toBeUndefined();
    expect(shown_notes(host)).toEqual(["Saved as shown"]);
  });

  it("Show All Notes shows every note until it runs again", () => {
    const { host, grid: target } = mount({ shownA1: true });

    target.actions.showAllNotes();
    expect(shown_notes(host).toSorted()).toEqual(["Check the totals", "Saved as shown"]);
    expect(target.getCommandState("showAllNotes").activity).toBe("active");

    target.actions.showAllNotes();
    expect(shown_notes(host)).toEqual(["Saved as shown"]);
  });
});
