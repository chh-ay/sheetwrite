import { afterAll, afterEach, beforeAll, describe, expect, it } from "bun:test";

import { EditController } from "../src/editor.js";
import { FormulaAssist } from "../src/formula-assist.js";
import type { AssistDeps } from "../src/formula-help.js";
import { DEFAULT_THEME, initSheetwrite, SheetwriteStore } from "../src/index.js";
import type { HighlightRange } from "../src/types.js";
import { makeWorkbook } from "./fixtures.js";

/** Formula help loads its chunk and the function table asynchronously. */
const LOAD_TIMEOUT_MS = 2_000;
const POLL_MS = 5;

let store: SheetwriteStore;
const SALES_UNITS = {
  name: "SalesUnits",
  range: { sheet: "s1", start: { row: 0, col: 1 }, end: { row: 1, col: 1 } },
};

beforeAll(async () => {
  await initSheetwrite();
  store = new SheetwriteStore(makeWorkbook(2));
});

afterAll(() => {
  store.dispose();
});

afterEach(() => {
  document.body.innerHTML = "";
});

async function wait_for(is_ready: () => boolean, what: string): Promise<void> {
  const deadline = Date.now() + LOAD_TIMEOUT_MS;
  while (!is_ready()) {
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await Bun.sleep(POLL_MS);
  }
}

function keydown(key: string): KeyboardEvent {
  return new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
}

// The help layer goes to the field's offset parent, which is the body in tests.
function items_of(): string[] {
  return [...document.querySelectorAll('[role="option"]')].map((el) => el.textContent ?? "");
}

function selected_item(): string | null {
  return document.querySelector('[role="option"][aria-selected="true"]')?.textContent ?? null;
}

function deps(highlights: (HighlightRange[] | null)[] = [], source = store): AssistDeps {
  return {
    highlightCells: (ranges) => {
      highlights.push(ranges);
    },
    sheet: () => "s1",
    cell: () => ({ sheet: "s1", row: 0, col: 0 }),
    store: source,
  };
}

/** A cell editor with formula help, as the grid builds it, after `begin`. */
function begin_edit(source = store): {
  editor: EditController;
  textarea: HTMLTextAreaElement;
  state: { cancelled: boolean; committed: string | null; highlights: (HighlightRange[] | null)[] };
} {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const state = {
    cancelled: false,
    committed: null as string | null,
    highlights: [] as (HighlightRange[] | null)[],
  };

  const editor = new EditController(host, deps(state.highlights, source));
  editor.begin({
    row: 0,
    col: 0,
    initial: "",
    selectAll: false,
    entering: false,
    percent: false,
    rect: { x: 10, y: 20, w: 80, h: 24 },
    label: "Edit A, row 1",
    theme: DEFAULT_THEME,
    focus: true,
    onText: () => {},
    onCommit: (value) => {
      state.committed = value;
    },
    onCancel: () => {
      state.cancelled = true;
    },
  });

  const textarea = document.querySelector("textarea.sheetwrite-editor");
  if (!(textarea instanceof HTMLTextAreaElement)) throw new Error("editor textarea missing");
  return { editor, textarea, state };
}

function type(textarea: HTMLTextAreaElement, text: string, caret = text.length): void {
  textarea.value = text;
  textarea.setSelectionRange(caret, caret);
  textarea.dispatchEvent(new Event("input"));
}

/** Type `text` and wait until the help lists `name`. */
async function type_until_listed(
  textarea: HTMLTextAreaElement,
  text: string,
  name: string,
): Promise<void> {
  type(textarea, text);
  await wait_for(() => items_of().includes(name), `${name} in the function list`);
}

describe("formula help loading", () => {
  it("lets keys through to the editor until the help has loaded", () => {
    const assist = new FormulaAssist(deps());
    expect(assist.handleKeyDown(keydown("Enter"))).toBe(false);
    expect(assist.isOpen).toBe(false);
  });
});

describe("function list", () => {
  it("moves with the arrow keys, wraps, and accepts with Enter", async () => {
    const { textarea } = begin_edit();
    await type_until_listed(textarea, "=CO", "COUNT");
    const items = items_of();
    expect(items.length).toBeGreaterThan(2);

    textarea.dispatchEvent(keydown("ArrowDown"));
    expect(selected_item()).toBe(items[1] ?? "missing");
    textarea.dispatchEvent(keydown("ArrowUp"));
    textarea.dispatchEvent(keydown("ArrowUp"));
    expect(selected_item()).toBe(items.at(-1) ?? "missing");

    textarea.dispatchEvent(keydown("Enter"));
    expect(textarea.value).toBe(`=${items.at(-1)}(`);
    expect(document.querySelector('[role="listbox"]')).toBeNull();
  });

  it("closes on the first Escape and cancels the edit on the second", async () => {
    const { editor, textarea, state } = begin_edit();
    await type_until_listed(textarea, "=SUM(A", "ABS");

    textarea.dispatchEvent(keydown("Escape"));
    expect(document.querySelector('[role="listbox"]')).toBeNull();
    expect(editor.isEditing).toBe(true);

    textarea.dispatchEvent(keydown("Escape"));
    expect(state.cancelled).toBe(true);
    expect(state.highlights.at(-1)).toBeNull();
  });

  // https://support.microsoft.com/en-us/excel/use-formula-autocomplete
  it("lists names, tables, table columns and argument values, with Excel's argument names", async () => {
    const workbook = makeWorkbook(2);
    const sheet = workbook.sheets[0]!;
    const named = new SheetwriteStore({
      ...workbook,
      namedRanges: [SALES_UNITS],
      sheets: [
        {
          ...sheet,
          tables: [
            {
              id: "orders",
              name: "Orders",
              range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 2 } },
              columns: [
                { id: "name", name: "Name" },
                { id: "amount", name: "Amount" },
                { id: "city", name: "City" },
              ],
              headerRow: true,
              totalsRow: false,
            },
          ],
        },
      ],
    });
    const { textarea } = begin_edit(named);
    await type_until_listed(textarea, "=Sa", "SalesUnits");
    type(textarea, "=Orders[A");
    expect(items_of()).toEqual(["Amount"]);

    type(textarea, "=VLOOKUP(A1,A1:B3,2,");
    expect(items_of()).toEqual(["TRUE - Approximate match", "FALSE - Exact match"]);
    textarea.dispatchEvent(keydown("ArrowDown"));
    textarea.dispatchEvent(keydown("Tab"));
    expect(textarea.value).toBe("=VLOOKUP(A1,A1:B3,2,FALSE");

    type(textarea, "=SUMIF(");
    const guide = document.querySelector(".sheetwrite-formula-signature")?.textContent;
    expect(guide).toBe("SUMIF(range, criteria, [sum_range])");
    named.dispose();
  });
});

describe("reference colours", () => {
  it("fills each referenced range in the colour of its text, and clears on commit", async () => {
    const { editor, textarea, state } = begin_edit();
    await type_until_listed(textarea, "=SU", "SUM");

    type(textarea, "=SUM(A1:B2)+C3+'Sheet 1'!A1:B2+Missing!A1");

    const ranges = state.highlights.at(-1) ?? [];
    expect(ranges.map(({ sheet, start, end }) => ({ sheet, start, end }))).toEqual([
      { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
      { sheet: "s1", start: { row: 2, col: 2 }, end: { row: 2, col: 2 } },
      { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 1, col: 1 } },
    ]);
    const [first, second, same_sheet] = ranges;
    expect(first?.color).not.toBe(second?.color);
    expect(same_sheet?.color).not.toBe(first?.color);

    const mirrored = [...document.querySelectorAll<HTMLElement>(".sheetwrite-formula-mirror span")];
    const a1b2 = mirrored.find((span) => span.textContent === "A1:B2");
    expect(a1b2?.style.color).toBeTruthy();
    expect(first?.color?.startsWith(a1b2!.style.color)).toBe(true);

    editor.commit("down");
    expect(state.committed).toBe("=SUM(A1:B2)+C3+'Sheet 1'!A1:B2+Missing!A1");
    expect(state.highlights.at(-1)).toBeNull();
    expect(document.querySelector(".sheetwrite-formula-mirror")).toBeNull();
  });
});

describe("result preview", () => {
  it("shows the result once typing pauses, and nothing for an unfinished formula", async () => {
    const { textarea } = begin_edit();
    const preview = () => document.querySelector(".sheetwrite-formula-preview")?.textContent ?? "";

    type(textarea, "=ROUND(1/3,2)*3");
    await wait_for(() => preview() === "= 0.99", "the preview of a value");
    expect(textarea.getAttribute("aria-describedby")).toContain(
      document.querySelector(".sheetwrite-formula-preview")?.id ?? "missing",
    );

    type(textarea, "=SEQUENCE(2,3,5)");
    await wait_for(() => preview() === "= 5 … (2 × 3 array)", "the preview of an array");

    type(textarea, "=RAND()");
    await wait_for(() => preview().startsWith("No preview"), "a refused preview");

    type(textarea, "=ROUND(");
    expect(preview()).toBe("");
  });

  // Excel shows no result while a function name is still being typed.
  it("shows nothing while the name at the caret is unfinished", async () => {
    const { textarea } = begin_edit();
    const preview = () => document.querySelector(".sheetwrite-formula-preview")?.textContent ?? "";

    await type_until_listed(textarea, "=AVER", "AVERAGE");
    // Longer than the pause after which the preview calculates.
    await Bun.sleep(300);
    expect(preview()).toBe("");

    type(textarea, "=AVERAGE(1,3)");
    await wait_for(() => preview() === "= 2", "the preview once the call is written");
  });

  // A host may delete the edited cell's sheet or dispose the store while the
  // preview waits for the typing pause. The preview then shows nothing; the
  // DOM reports an error thrown from its timer as a window `error` event.
  it("shows no result for a sheet deleted, or a store disposed, while typing pauses", async () => {
    const base = makeWorkbook(2);
    const first = base.sheets[0];
    if (!first) throw new Error("the fixture has no sheet");
    const preview = () => document.querySelector(".sheetwrite-formula-preview")?.textContent ?? "";
    const errors: unknown[] = [];
    const on_error = (event: ErrorEvent) => errors.push(event.error);
    window.addEventListener("error", on_error);

    try {
      for (const ending of ["delete the sheet", "dispose the store"] as const) {
        const source = new SheetwriteStore({
          ...base,
          sheets: [first, { ...first, id: "s2", name: "Other" }],
        });
        const { textarea } = begin_edit(source);
        type(textarea, "=1+2");
        await wait_for(() => preview() === "= 3", "the first preview");

        type(textarea, "=1+3");
        if (ending === "delete the sheet") {
          const tx = { patches: [{ op: "removeSheet" as const, sheet: "s1" }] };
          expect(source.applyTransaction(tx).status).toBe("applied");
        } else {
          source.dispose();
        }
        await wait_for(() => preview() === "", `no preview once ${ending} is done`);
        expect(errors).toEqual([]);

        if (ending === "delete the sheet") source.dispose();
        document.body.innerHTML = "";
      }
    } finally {
      window.removeEventListener("error", on_error);
    }
  });
});

describe("fixes for live errors", () => {
  it("offers the fix under the error and applies it with Tab or a click", async () => {
    const named = new SheetwriteStore({ ...makeWorkbook(2), namedRanges: [SALES_UNITS] });
    const { textarea } = begin_edit(named);
    const fix = () => document.querySelector<HTMLButtonElement>(".sheetwrite-formula-fix");
    await type_until_listed(textarea, "=SU", "SUM");

    type(textarea, "=SUMM(A1:A3)");
    expect(fix()?.textContent).toBe("Did you mean SUM?");
    textarea.dispatchEvent(keydown("Tab"));
    expect(textarea.value).toBe("=SUM(A1:A3)");
    expect(fix()).toBeNull();

    type(textarea, "=SUM(A1:A3))+1");
    expect(fix()?.textContent).toBe("Remove the extra )");
    fix()?.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
    expect(textarea.value).toBe("=SUM(A1:A3)+1");

    // The caret away from the end, where a missing ) shows, and outside the name SUM.
    type(textarea, "=SUM(A1:A3", 5);
    expect(fix()?.textContent).toBe("Add the missing )");
    textarea.dispatchEvent(keydown("Tab"));
    expect(textarea.value).toBe("=SUM(A1:A3)");

    type(textarea, "=SalesUnit*2");
    expect(fix()?.textContent).toBe("Did you mean SalesUnits?");
    textarea.dispatchEvent(keydown("Tab"));
    expect(textarea.value).toBe("=SalesUnits*2");
    named.dispose();
  });

  it("spells a table column that needs escapes as Excel does", async () => {
    const workbook = makeWorkbook(6);
    const sheet = workbook.sheets[0];
    if (sheet === undefined) throw new Error("the fixture has no sheet");
    const columns = ["It's", "a@b", "Time: start"].map((name) => ({ id: name, name }));
    const source = new SheetwriteStore({
      ...workbook,
      sheets: [
        {
          ...sheet,
          tables: [
            {
              id: "t",
              name: "Sales",
              range: { sheet: "s1", start: { row: 0, col: 0 }, end: { row: 3, col: 2 } },
              headerRow: true,
              totalsRow: false,
              columns,
            },
          ],
        },
      ],
    });
    const { textarea } = begin_edit(source);
    const fix = () => document.querySelector<HTMLButtonElement>(".sheetwrite-formula-fix");
    await type_until_listed(textarea, "=SU", "SUM");

    for (const [typed, fixed] of [
      ["=SUM(Sales[It's])", "=SUM(Sales[It''s])"],
      ["=SUM(Sales[a@b])*2", "=SUM(Sales[a'@b])*2"],
      ["=[@a@b]", "=[@[a'@b]]"],
      ["=[@Time: start]", "=[@[Time: start]]"],
    ] as const) {
      type(textarea, typed);
      expect(fix()?.textContent).toStartWith("Write [");
      textarea.dispatchEvent(keydown("Tab"));
      expect(textarea.value).toBe(fixed);
      expect(fix()).toBeNull();
    }

    type(textarea, "=SUM(Sales[Time: start])");
    expect(fix()).toBeNull();
    source.dispose();
  });

  it("commits the fixed formula on Enter, as without a fix", async () => {
    const { textarea, state } = begin_edit();
    await type_until_listed(textarea, "=SU", "SUM");

    type(textarea, "=SUMM(A1:A3)");
    textarea.dispatchEvent(keydown("Tab"));
    expect(textarea.value).toBe("=SUM(A1:A3)");
    // The caret now ends the name SUM, but the fix opens no function list.
    expect(items_of()).toEqual([]);
    textarea.dispatchEvent(keydown("Enter"));
    expect(state.committed).toBe("=SUM(A1:A3)");
  });
});
