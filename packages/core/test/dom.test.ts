import { describe, expect, test } from "bun:test";

import { h, s } from "../src/dom.js";

describe("h", () => {
  test("sets the class from a list, skipping false and null entries", () => {
    const is_open = false;
    const row = h("div", { class: ["sheetwrite-row", is_open && "open", null, "selected"] });

    expect(row.className).toBe("sheetwrite-row selected");
  });

  test("skips false, null and undefined children and writes numbers as text", () => {
    const has_hint = false;
    const label = h("span", null, "Row ", 3, has_hint && h("b", null, "hint"), null, undefined);

    expect(label.textContent).toBe("Row 3");
    expect(label.childNodes).toHaveLength(2);
  });

  test("attaches listeners from on, typed by event", () => {
    const keys: string[] = [];
    const field = h("input", { on: { keydown: (event) => keys.push(event.key) } });

    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));

    expect(keys).toEqual(["Enter"]);
  });

  test("sets style properties and custom properties", () => {
    const box = h("div", { style: { width: "12px", "--sheetwrite-depth": "2" } });

    expect(box.style.width).toBe("12px");
    expect(box.style.getPropertyValue("--sheetwrite-depth")).toBe("2");
  });
});

describe("s", () => {
  test("creates SVG elements whose props are attributes", () => {
    const icon = s(
      "svg",
      { viewBox: "0 0 20 20", "aria-hidden": "true", class: "sheetwrite-icon" },
      s("path", { d: "M2 2h16", "stroke-width": 2 }),
    );

    expect(icon.namespaceURI).toBe("http://www.w3.org/2000/svg");
    expect(icon.getAttribute("viewBox")).toBe("0 0 20 20");
    expect(icon.getAttribute("class")).toBe("sheetwrite-icon");
    expect(icon.firstElementChild?.getAttribute("stroke-width")).toBe("2");
  });
});

// Props that must not type-check: the core typecheck fails when one does.
// Never called, since some of them would throw at run time.
function _props_that_do_not_compile(): void {
  // @ts-expect-error clientWidth is readonly.
  h("div", { clientWidth: 4 });
  // @ts-expect-error children is readonly.
  h("div", { children: null });
  // @ts-expect-error classList is not set by assignment.
  h("div", { classList: "a" });
  // @ts-expect-error a method is not a prop.
  h("div", { focus: null });
  // @ts-expect-error a form's index signature does not admit unknown keys.
  h("form", { colour: "red" });
  // @ts-expect-error a click listener takes a MouseEvent, not a KeyboardEvent.
  h("button", { on: { click: (event: KeyboardEvent) => event.key } });
  // @ts-expect-error onclick goes through on.
  h("button", { onclick: () => undefined });
  // @ts-expect-error an unknown style property.
  h("div", { style: { colour: "red" } });
  // @ts-expect-error style is an object, never an assigned string.
  h("div", { style: "color: red" });
  // @ts-expect-error innerHTML parses markup.
  h("div", { innerHTML: "<b>bold</b>" });
  // @ts-expect-error an SVG attribute the chrome does not draw with.
  s("path", { dd: "M0 0" });
}
