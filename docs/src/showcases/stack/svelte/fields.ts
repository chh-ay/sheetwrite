import type { Group, Item } from "./budget.js";

interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** Splits a box into one part for each value, as large as the value and as square as it can be. */
function split(values: readonly number[], box: Box): Box[] {
  const total = values.reduce((sum, value) => sum + value, 0) || 1;
  const areas = values.map((value) => Math.max((value / total) * box.width * box.height, 0.01));
  const parts: Box[] = [];
  let { x, y, width, height } = box;
  while (parts.length < areas.length) {
    // A row along the shorter side takes parts as long as they get more square.
    const side = Math.max(Math.min(width, height), 0.01);
    let row: number[] = [];
    let sum = 0;
    let worst = Infinity;
    for (const area of areas.slice(parts.length)) {
      const next = sum + area;
      const longest = Math.max(
        ...[...row, area].map((each) => {
          const ratio = (side * side * each) / (next * next);
          return Math.max(ratio, 1 / ratio);
        }),
      );
      if (longest > worst) break;
      row = [...row, area];
      [sum, worst] = [next, longest];
    }
    const thick = sum / side;
    const is_wide = width >= height;
    let along = 0;
    for (const area of row) {
      const length = area / thick;
      parts.push(
        is_wide
          ? { x, y: y + along, width: thick, height: length }
          : { x: x + along, y, width: length, height: thick },
      );
      along += length;
    }
    if (is_wide) [x, width] = [x + thick, width - thick];
    else [y, height] = [y + thick, height - thick];
  }
  return parts;
}

const pen = document.createElement("canvas").getContext("2d");

function text_width(text: string, font: string): number {
  if (pen === null) return Infinity;
  pen.font = font;
  return pen.measureText(text).width;
}

/** The lines that `text` takes in `room`, broken between words, and the widest one. */
function wrap(text: string, font: string, room: number): { lines: number; wide: number } {
  let [lines, wide, line] = [1, 0, ""];
  for (const word of text.split(" ")) {
    const longer = line === "" ? word : `${line} ${word}`;
    if (line !== "" && text_width(longer, font) > room) [lines, line] = [lines + 1, word];
    else line = longer;
    wide = Math.max(wide, text_width(line, font));
  }
  return { lines, wide };
}

/** The space between two fields, which is part of each field's box. */
export const GAP = 3;

/** What a field shows, and how: upright, on one line, or the number under the name. */
interface Label {
  readonly name: string;
  readonly amount: string;
  readonly mark: string;
  readonly layout: "stacked" | "line" | "upright";
  readonly padding: number;
  readonly nameSize: number;
  readonly amountSize: number;
}

/**
 * The label that fits into a field. A cut number would be a wrong one, so where
 * both don't fit, a field shows its name alone, or nothing.
 */
function label(item: Item, box: Box, family: string): Label | undefined {
  const is_large = box.width > 130 && box.height > 70;
  const big = Math.max(13, Math.min(46, Math.sqrt(box.width * box.height) / 6.5));
  const steps = [
    { padding: 11, nameSize: 15, amountSize: big },
    { padding: 7, nameSize: 13, amountSize: big },
    { padding: 4, nameSize: 11, amountSize: 11 },
  ].slice(is_large ? 0 : 1);
  const amount = `$${item.spent.toLocaleString("en-US")}`;
  const over = (item.spent - item.planned).toLocaleString("en-US");
  const tries = steps.map((step) => {
    const font = `600 ${step.nameSize}px ${family}`;
    const room = box.width - GAP - 2 * step.padding;
    // The display face of the numbers is wider.
    const digits = (size: number) => text_width(amount, `800 ${size}px ${family}`) * 1.2;
    return {
      step,
      wide: text_width(item.name, font),
      wrapped: wrap(item.name, font, room),
      digits,
      line: step.nameSize * 1.25,
      room,
      high: box.height - GAP - 2 * step.padding,
    };
  });

  for (const { step, wide, wrapped, digits, line, room, high } of tries) {
    const { nameSize } = step;
    const used = wrapped.lines * line + step.amountSize * 1.1;
    if (Math.max(wrapped.wide, digits(step.amountSize)) <= room && used <= high) {
      const mark = [`$${over} over`, `+$${over}`].find(
        (words) => text_width(words, `700 14px ${family}`) + 16 <= room,
      );
      const has_mark = item.spent > item.planned && used + 26 <= high;
      return {
        ...step,
        name: item.name,
        amount,
        mark: has_mark ? (mark ?? "") : "",
        layout: "stacked",
      };
    }
    const both = wide + 6 + digits(nameSize);
    const small = { ...step, amountSize: nameSize, name: item.name, amount, mark: "" };
    if (both <= room && line <= high) return { ...small, layout: "line" };
    if (both <= high && line <= room) return { ...small, layout: "upright" };
  }
  for (const { step, wide, wrapped, line, room, high } of tries) {
    const alone = { ...step, name: item.name, amount: "", mark: "" };
    if (wrapped.wide <= room && wrapped.lines * line <= high)
      return { ...alone, layout: "stacked" };
    if (wide <= high && line <= room) return { ...alone, layout: "upright" };
  }
  return undefined;
}

/** The row of the field that stands for the small ones. */
const TOGETHER = -1;

/** The fields of the groups, the largest group and the largest item first. */
function place(groups: readonly Group[], width: number, height: number, family: string) {
  const of = ({ items }: Group) => items.reduce((sum, { spent }) => sum + spent, 0);
  const sorted = groups.toSorted((a, b) => of(b) - of(a));
  const boxes = split(sorted.map(of), { x: 0, y: 0, width, height });
  return sorted.flatMap((group, g) => {
    const box = boxes[g];
    if (box === undefined) return [];
    const items = group.items.toSorted((a, b) => b.spent - a.spent);
    const parts = split(
      items.map(({ spent }) => spent),
      box,
    );
    return items.flatMap((item, i) => {
      const part = parts[i];
      return part === undefined ? [] : [{ ...part, item, group, text: label(item, part, family) }];
    });
  });
}

/** The fields of the month. Items whose field has no room for a name stand together in one: "7 more". */
export function fields(groups: readonly Group[], width: number, height: number, family: string) {
  const small = new Set<number>();
  for (;;) {
    const apart = groups.flatMap((group) => {
      const items = group.items.filter(({ row, spent }) => spent > 0 && !small.has(row));
      return items.length === 0 ? [] : [{ ...group, items }];
    });
    const rest = groups.flatMap(({ items }) => items.filter(({ row }) => small.has(row)));
    const sum = (amounts: readonly number[]) => amounts.reduce((all, amount) => all + amount, 0);
    const together: Item = {
      name: `${rest.length} more`,
      row: TOGETHER,
      planned: sum(rest.map(({ planned }) => planned)),
      spent: sum(rest.map(({ spent }) => spent)),
    };
    const grey = { name: "", color: "#c9cec9", ink: "#232823", items: [together] };
    const shown = place(rest.length > 0 ? [...apart, grey] : apart, width, height, family);
    const apart_ones = shown.filter(({ item }) => item !== together);
    const nameless = apart_ones.filter(({ text }) => text === undefined);
    // The field of the small ones needs room for its name, too: the next small one joins it.
    if (nameless.length === 0 && rest.length > 0 && shown.length > apart_ones.length) {
      const is_named = shown.some(({ item, text }) => item === together && text !== undefined);
      const smallest = apart_ones.toSorted((a, b) => a.item.spent - b.item.spent)[0];
      if (!is_named && smallest !== undefined) nameless.push(smallest);
    }
    if (nameless.length === 0) {
      return shown.map((field) => ({
        ...field,
        // The field of the small ones leads to the first of them, and says what they are.
        row: field.item === together ? (rest[0]?.row ?? TOGETHER) : field.item.row,
        title: (field.item === together ? rest : [field.item])
          .map(({ name, spent, planned }) => `${name}: $${spent} of $${planned}`)
          .join(", "),
      }));
    }
    for (const { item } of nameless) small.add(item.row);
  }
}
