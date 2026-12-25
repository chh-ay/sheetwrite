import { serialToDate } from "@sheetwrite/core";

import { DRAWINGS, SIGN } from "./drawings.js";
import type { Invoice } from "./order.js";

const LINE = `
  <li>
    <button type="button">
      <svg viewBox="0 0 48 44" aria-hidden="true"></svg>
      <span><b data-item></b><small><span data-count></span> <em data-discount></em></small></span>
      <strong data-total></strong>
    </button>
  </li>`;

const LETTER = `
  <article>
    <header>
      <svg viewBox="0 0 64 64" aria-hidden="true">${SIGN}</svg>
      <p><b>Oak &amp; Field</b><small>Furniture makers, 12 Mill Lane, Bristol</small></p>
      <h2>Invoice</h2>
    </header>
    <dl>
      <div><dt>For</dt><dd data-customer></dd></div>
      <div><dt>Number</dt><dd data-number></dd></div>
      <div><dt>Date</dt><dd data-date></dd></div>
    </dl>
    <ul></ul>
    <footer>
      <p>Subtotal <span data-subtotal></span></p>
      <p><span data-rate></span> <span data-tax></span></p>
      <p>To pay <strong data-pay></strong></p>
    </footer>
  </article>`;

const dollars = (amount: number) =>
  amount.toLocaleString("en-US", { style: "currency", currency: "USD" });
const percent = (part: number) => part.toLocaleString("en-US", { style: "percent" });

function write(place: Element, name: string, text: string): void {
  const element = place.querySelector(`[data-${name}]`);
  if (element !== null) element.textContent = text;
}

/** The letter that the customer gets, in `place`; `onPress` hears which line is pressed. */
export function createLetter(place: HTMLElement, onPress: (line: number) => void) {
  place.innerHTML = LETTER;
  const list = place.querySelector("ul");

  function show(invoice: Invoice): void {
    write(place, "customer", invoice.customer);
    write(place, "number", invoice.number);
    const date = serialToDate(invoice.date);
    write(place, "date", date.toLocaleDateString("en-US", { timeZone: "UTC", dateStyle: "long" }));
    write(place, "subtotal", dollars(invoice.subtotal));
    write(place, "rate", `Tax, ${percent(invoice.rate)}`);
    write(place, "tax", dollars(invoice.tax));
    write(place, "pay", dollars(invoice.toPay));
    if (list === null) return;
    if (list.childElementCount === 0) list.innerHTML = LINE.repeat(invoice.lines.length);
    for (const [i, { item, quantity, price, discount, total }] of invoice.lines.entries()) {
      const line = list.children[i];
      if (!(line instanceof HTMLElement)) continue;
      line.hidden = item === "";
      const drawing = line.querySelector("svg");
      if (drawing !== null && drawing.dataset.drawing !== item) {
        drawing.dataset.drawing = item;
        drawing.innerHTML = Object.entries(DRAWINGS).find(([name]) => name === item)?.[1] ?? "";
      }
      write(line, "item", item);
      write(line, "count", `${quantity} × ${dollars(price)}`);
      write(line, "discount", discount > 0 ? `${percent(discount)} off` : "");
      write(line, "total", dollars(total));
    }
  }

  list?.addEventListener("click", ({ target }) => {
    const line = target instanceof Element ? target.closest("li") : null;
    if (line !== null) onPress([...list.children].indexOf(line));
  });

  return {
    show,
    /** Marks the line whose row is selected in the sheet. */
    mark(selected: number): void {
      for (const [i, line] of [...(list?.children ?? [])].entries()) {
        line.toggleAttribute("data-selected", i === selected);
      }
    },
  };
}
